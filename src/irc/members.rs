use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use serde::Serialize;

/// One nickname on a channel with its IRC status prefix (e.g. `@` op, `+` voice).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChannelMember {
    pub nick: String,
    pub prefix: String,
}

impl ChannelMember {
    pub fn from_token(token: &str) -> Option<Self> {
        let token = token.trim();
        let prefix_len = token
            .chars()
            .take_while(|c| matches!(c, '@' | '+' | '%' | '&' | '~' | '!'))
            .map(char::len_utf8)
            .sum::<usize>();
        let nick = &token[prefix_len..];
        if nick.is_empty() {
            return None;
        }
        Some(Self {
            nick: nick.to_owned(),
            prefix: token[..prefix_len].to_owned(),
        })
    }
}

/// Per-network channel member lists updated from NAMES (353/366) and JOIN/PART/QUIT/NICK.
#[derive(Default)]
pub struct MemberStore {
    // network_id -> lowercase channel name -> members (sorted by nick)
    inner: Mutex<HashMap<i64, HashMap<String, Vec<ChannelMember>>>>,
    // channels with a fragmented NAMES reply in progress (network_id, lowercase channel name)
    pending: Mutex<HashSet<(i64, String)>>,
}

impl MemberStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn list(&self, network_id: i64, channel_name: &str) -> Vec<ChannelMember> {
        let key = channel_name.to_ascii_lowercase();
        self.inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .get(&network_id)
            .and_then(|channels| channels.get(&key))
            .cloned()
            .unwrap_or_default()
    }

    /// Appends one 353 names chunk. The first chunk for a channel replaces its list; subsequent
    /// chunks before 366 append.
    pub fn push_names(&self, network_id: i64, channel_name: &str, names: &str) {
        let key = channel_name.to_ascii_lowercase();
        let first = self
            .pending
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .insert((network_id, key.clone()));

        let mut inner = self.inner.lock().unwrap_or_else(|poison| poison.into_inner());
        let members = inner
            .entry(network_id)
            .or_default()
            .entry(key)
            .or_default();
        if first {
            members.clear();
        }
        for token in names.split_whitespace() {
            if let Some(member) = ChannelMember::from_token(token)
                && !members
                    .iter()
                    .any(|existing| existing.nick.eq_ignore_ascii_case(&member.nick))
            {
                members.push(member);
            }
        }
        sort_members(members);
    }

    /// Marks the NAMES reply complete and returns the final list.
    pub fn end_names(&self, network_id: i64, channel_name: &str) -> Vec<ChannelMember> {
        let key = channel_name.to_ascii_lowercase();
        self.pending
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .remove(&(network_id, key));
        self.list(network_id, channel_name)
    }

    pub fn add(&self, network_id: i64, channel_name: &str, nick: &str) -> Vec<ChannelMember> {
        let key = channel_name.to_ascii_lowercase();
        let nick = nick.trim();
        let mut inner = self.inner.lock().unwrap_or_else(|poison| poison.into_inner());
        let members = inner.entry(network_id).or_default().entry(key).or_default();
        if !nick.is_empty()
            && !members
                .iter()
                .any(|existing| existing.nick.eq_ignore_ascii_case(nick))
        {
            members.push(ChannelMember {
                nick: nick.to_owned(),
                prefix: String::new(),
            });
            sort_members(members);
        }
        members.clone()
    }

    pub fn remove(&self, network_id: i64, channel_name: &str, nick: &str) -> Vec<ChannelMember> {
        let key = channel_name.to_ascii_lowercase();
        let mut inner = self.inner.lock().unwrap_or_else(|poison| poison.into_inner());
        let Some(members) = inner
            .get_mut(&network_id)
            .and_then(|channels| channels.get_mut(&key))
        else {
            return Vec::new();
        };
        members.retain(|member| !member.nick.eq_ignore_ascii_case(nick.trim()));
        members.clone()
    }

    /// Removes a nick from every channel on the network; returns the affected channel keys.
    pub fn remove_everywhere(&self, network_id: i64, nick: &str) -> Vec<String> {
        let mut touched = Vec::new();
        let mut inner = self.inner.lock().unwrap_or_else(|poison| poison.into_inner());
        let Some(channels) = inner.get_mut(&network_id) else {
            return touched;
        };
        for (channel, members) in channels.iter_mut() {
            let before = members.len();
            members.retain(|member| !member.nick.eq_ignore_ascii_case(nick.trim()));
            if members.len() != before {
                touched.push(channel.clone());
            }
        }
        touched
    }

    /// Renames a nick in every channel on the network; returns the affected channel keys.
    pub fn rename_everywhere(&self, network_id: i64, old_nick: &str, new_nick: &str) -> Vec<String> {
        let mut touched = Vec::new();
        let mut inner = self.inner.lock().unwrap_or_else(|poison| poison.into_inner());
        let Some(channels) = inner.get_mut(&network_id) else {
            return touched;
        };
        for (channel, members) in channels.iter_mut() {
            let mut changed = false;
            for member in members.iter_mut() {
                if member.nick.eq_ignore_ascii_case(old_nick.trim()) {
                    member.nick = new_nick.trim().to_owned();
                    changed = true;
                }
            }
            if changed {
                sort_members(members);
                touched.push(channel.clone());
            }
        }
        touched
    }

    pub fn clear_network(&self, network_id: i64) {
        self.inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .remove(&network_id);
    }
}

fn sort_members(members: &mut [ChannelMember]) {
    members.sort_by(|left, right| {
        right
            .prefix
            .chars()
            .count()
            .cmp(&left.prefix.chars().count())
            .then_with(|| left.nick.to_ascii_lowercase().cmp(&right.nick.to_ascii_lowercase()))
    });
}

fn is_channel(param: &str) -> bool {
    matches!(param.chars().next(), Some('#' | '&' | '+' | '!'))
}

/// Extracts `(channel, names)` from a 353 RPL_NAMREPLY message.
pub fn parse_names_reply(params: &[String], trailing: Option<&str>) -> Option<(String, String)> {
    let channel = params.iter().find(|param| is_channel(param)).cloned()?;
    let names = trailing.unwrap_or_default().to_owned();
    Some((channel, names))
}

/// Extracts the channel from a 366 RPL_ENDOFNAMES message.
pub fn parse_end_of_names(params: &[String]) -> Option<String> {
    params.iter().find(|param| is_channel(param)).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_split_prefix_and_nick() {
        let op = ChannelMember::from_token("@alice").unwrap();
        assert_eq!(op, ChannelMember { nick: "alice".into(), prefix: "@".into() });
        let voiced = ChannelMember::from_token("+bob").unwrap();
        assert_eq!(voiced, ChannelMember { nick: "bob".into(), prefix: "+".into() });
        let multi = ChannelMember::from_token("@+carol").unwrap();
        assert_eq!(multi, ChannelMember { nick: "carol".into(), prefix: "@+".into() });
        let plain = ChannelMember::from_token("dave").unwrap();
        assert_eq!(plain, ChannelMember { nick: "dave".into(), prefix: String::new() });
        assert!(ChannelMember::from_token("@").is_none());
    }

    #[test]
    fn names_reply_fragments_replace_then_append_until_366() {
        let store = MemberStore::new();
        store.push_names(1, "#rust", "@alice +bob");
        store.push_names(1, "#rust", "carol");
        let members = store.end_names(1, "#rust");
        assert_eq!(members.len(), 3);
        assert_eq!(members[0].nick, "alice");
        assert_eq!(members[0].prefix, "@");

        store.push_names(1, "#rust", "dave");
        let members = store.end_names(1, "#rust");
        assert_eq!(members.len(), 1);
        assert_eq!(members[0].nick, "dave");
    }

    #[test]
    fn join_part_quit_nick_update_membership() {
        let store = MemberStore::new();
        store.push_names(1, "#rust", "@alice bob");
        store.end_names(1, "#rust");

        store.add(1, "#rust", "carol");
        assert_eq!(store.list(1, "#RUST").len(), 3);

        store.remove(1, "#rust", "bob");
        assert_eq!(store.list(1, "#rust").len(), 2);

        let touched = store.rename_everywhere(1, "carol", "carol2");
        assert_eq!(touched, vec!["#rust".to_owned()]);
        assert!(store.list(1, "#rust").iter().any(|m| m.nick == "carol2"));

        let touched = store.remove_everywhere(1, "carol2");
        assert_eq!(touched, vec!["#rust".to_owned()]);
        assert_eq!(store.list(1, "#rust").len(), 1);
    }

    #[test]
    fn parses_353_and_366() {
        let params = vec!["me".to_owned(), "=".to_owned(), "#rust".to_owned()];
        assert_eq!(
            parse_names_reply(&params, Some("@alice bob")),
            Some(("#rust".to_owned(), "@alice bob".to_owned()))
        );
        let end = vec!["me".to_owned(), "#rust".to_owned()];
        assert_eq!(parse_end_of_names(&end), Some("#rust".to_owned()));
    }
}

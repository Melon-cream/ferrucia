use super::api::{Capabilities, MessageType, Modifier, Plugin, PluginApi, PluginInvocation, SnippetSummary};

/// Example plugin: registers keyboard shortcuts. Ctrl+K asks the browser to open the snippet
/// palette; Ctrl+Shift+L asks the client to focus the search box.
pub struct ShortcutPlugin;

impl Plugin for ShortcutPlugin {
    fn name(&self) -> &str {
        "shortcut-plugin"
    }

    fn version(&self) -> &str {
        "1.0.0"
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::none().with_shortcuts().with_menu_items()
    }

    fn on_load(&mut self, api: &PluginApi) {
        let _ = api.register_shortcut("k", &[Modifier::Ctrl], "Open the snippet palette", |invocation| {
            invocation.open_snippet_palette();
        });
        let _ = api.register_shortcut("l", &[Modifier::Ctrl, Modifier::Shift], "Focus the search box", |invocation| {
            invocation.focus_search();
        });
        let _ = api.register_menu_item(
            super::api::MenuLocation::MainMenu,
            "Open snippet palette",
            |invocation| invocation.open_snippet_palette(),
        );
    }

    fn on_unload(&mut self) {}
}

/// Example plugin: sends saved snippets. `/snippet <name>` sends the snippet body through the
/// core flood queue; `/snippets` lists the saved snippets.
pub struct SnippetPlugin;

impl Plugin for SnippetPlugin {
    fn name(&self) -> &str {
        "snippet-plugin"
    }

    fn version(&self) -> &str {
        "1.0.0"
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::none().with_commands().with_send()
    }

    fn on_load(&mut self, api: &PluginApi) {
        let _ = api.register_command(
            "snippet",
            "Send a saved snippet: /snippet <name>",
            |invocation: &PluginInvocation| {
                let name = invocation.args.trim();
                if name.is_empty() {
                    invocation.fail("usage: /snippet <name>");
                    return;
                }
                let Some(snippet) = find_snippet(invocation, name) else {
                    invocation.fail(format!("no snippet named `{name}`"));
                    return;
                };
                let Some(channel_id) = invocation.channel_id else {
                    invocation.fail("open a channel first");
                    return;
                };
                match invocation
                    .api()
                    .send_message(channel_id, &snippet.content, MessageType::Privmsg)
                {
                    Ok(id) => invocation.set_output(format!("queued snippet `{}` ({id})", snippet.name)),
                    Err(error) => invocation.fail(error.to_string()),
                }
            },
        );
        let _ = api.register_command("snippets", "List saved snippets", |invocation: &PluginInvocation| {
            let names: Vec<String> = invocation
                .snippets
                .iter()
                .map(|snippet| snippet.name.clone())
                .collect();
            if names.is_empty() {
                invocation.set_output("no snippets saved");
            } else {
                invocation.set_output(names.join(", "));
            }
        });
    }

    fn on_unload(&mut self) {}
}

fn find_snippet<'a>(invocation: &'a PluginInvocation, name: &str) -> Option<&'a SnippetSummary> {
    invocation
        .snippets
        .iter()
        .find(|snippet| snippet.name.eq_ignore_ascii_case(name))
}

pub fn builtin_plugins() -> Vec<Box<dyn Plugin>> {
    vec![Box::new(ShortcutPlugin), Box::new(SnippetPlugin)]
}

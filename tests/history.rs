use app::models::{Channel, Message, Network};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;

const TOKEN: &str = "test-token";

async fn seed_channel(network_name: &str, channel_name: &str) -> laravel::Result<Channel> {
    let network = match Network::query().filter(Network::name.eq(network_name)).first().await? {
        Some(network) => network,
        None => {
            create!(Network {
                name: network_name,
                server_host: "irc.example.net",
                encoding: "utf-8",
                nickname: "webtest",
            })
            .await?
        }
    };
    create!(Channel { network_id: network.id, name: channel_name, joined: true }).await
}

async fn seed_message(channel: &Channel, sender: &str, second: i64) -> laravel::Result<Message> {
    create!(Message {
        network_id: channel.network_id,
        channel_id: Some(channel.id),
        message_type: "privmsg",
        sender_nick: sender,
        timestamp: Timestamp::from_second(1_766_000_000 + second).expect("timestamp"),
        log_file_path: "history/none.log",
        log_file_line: 1,
    })
    .await
}

async fn page(app: &Application, channel: &Channel, query: &str) -> Vec<i64> {
    let response = app
        .get(&format!("/api/channels/{}/messages{query}", channel.id))
        .token(TOKEN)
        .await;
    response.assert_ok();
    response.json()["data"]["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .map(|message| message["id"].as_i64().expect("id"))
        .collect()
}

#[laravel::test]
async fn without_parameters_the_latest_messages_come_oldest_first(app: Application) -> laravel::Result<()> {
    let channel = seed_channel("historylatest", "#latest").await?;
    let mut ids = Vec::new();
    for second in 0..205 {
        ids.push(seed_message(&channel, "alice", second).await?.id);
    }

    let response = app.get(&format!("/api/channels/{}/messages", channel.id)).token(TOKEN).await;
    response.assert_ok().assert_json_path("success", true);
    let body = response.json();
    let keys: Vec<&String> = body["data"].as_object().expect("data").keys().collect();
    assert_eq!(keys, ["messages"]);

    assert_eq!(page(&app, &channel, "").await, ids[5..]);

    Ok(())
}

#[laravel::test]
async fn before_pages_follow_the_timestamp_then_id_order(app: Application) -> laravel::Result<()> {
    let channel = seed_channel("historycursor", "#cursor").await?;
    let live_a = seed_message(&channel, "live", 100).await?;
    let live_b = seed_message(&channel, "live", 101).await?;
    // Imported later, so higher ids, but older times; two of them share a second.
    let old_a = seed_message(&channel, "old", 10).await?;
    let tie_a = seed_message(&channel, "old", 50).await?;
    let tie_b = seed_message(&channel, "old", 50).await?;
    let old_b = seed_message(&channel, "old", 60).await?;
    let ordered = [old_a.id, tie_a.id, tie_b.id, old_b.id, live_a.id, live_b.id];

    assert_eq!(page(&app, &channel, "").await, ordered);
    assert_eq!(page(&app, &channel, &format!("?before={}&limit=2", live_a.id)).await, [tie_b.id, old_b.id]);
    assert_eq!(page(&app, &channel, &format!("?before={}&limit=2", tie_b.id)).await, [old_a.id, tie_a.id]);
    assert_eq!(page(&app, &channel, &format!("?before={}", tie_b.id)).await, [old_a.id, tie_a.id]);

    let mut seen = Vec::new();
    let mut before = live_b.id;
    loop {
        let ids = page(&app, &channel, &format!("?before={before}&limit=2")).await;
        if ids.is_empty() {
            break;
        }
        before = ids[0];
        seen = [ids, seen].concat();
    }
    assert_eq!(seen, ordered[..5]);

    assert!(page(&app, &channel, &format!("?before={}", old_a.id)).await.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_cursor_from_another_channel_is_rejected(app: Application) -> laravel::Result<()> {
    let mine = seed_channel("historyother", "#mine").await?;
    let theirs = seed_channel("historyother", "#theirs").await?;
    seed_message(&mine, "alice", 1).await?;
    let foreign = seed_message(&theirs, "bob", 2).await?;
    seed_message(&theirs, "bob", 1).await?;

    for before in [foreign.id, foreign.id + 1000] {
        app.get(&format!("/api/channels/{}/messages?before={before}", mine.id))
            .token(TOKEN)
            .await
            .assert_status(404)
            .assert_json_path("success", false)
            .assert_json_path("error.code", "NOT_FOUND");
    }

    Ok(())
}

#[laravel::test]
async fn the_page_size_defaults_to_200_and_stops_at_500(app: Application) -> laravel::Result<()> {
    let channel = seed_channel("historylimit", "#limit").await?;
    for second in 0..510 {
        seed_message(&channel, "alice", second).await?;
    }

    assert_eq!(page(&app, &channel, "?limit=1000").await.len(), 500);
    assert_eq!(page(&app, &channel, "?limit=500").await.len(), 500);
    assert_eq!(page(&app, &channel, "?limit=7").await.len(), 7);
    assert_eq!(page(&app, &channel, "?limit=0").await.len(), 200);
    assert_eq!(page(&app, &channel, "?limit=-3").await.len(), 200);

    Ok(())
}

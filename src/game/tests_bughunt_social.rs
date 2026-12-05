//! The bug hunt's findings on mail, auctions and the social services
//! (`social`), each shown through the protocol.

use std::sync::Arc;
use std::time::{Duration, Instant};

use wow_world_messages::Guid;
use wow_world_messages::vanilla::opcodes::ServerOpcodeMessage;
use wow_world_messages::vanilla::*;

use crate::game::Realm;
use crate::game::guid;
use crate::game::harness::{self, Client};
use crate::game::map::{Map, MapKey};
use crate::game::social::auction::Auction;
use crate::game::social::mail;
use crate::game::store::ItemRow;
use crate::game::tests_p3_items::{AXE, auction_data, auctioneer};

async fn on_map<T: Send + 'static>(
    realm: &Arc<Realm>,
    f: impl FnOnce(&mut Map) -> T + Send + 'static,
) -> T {
    realm
        .maps
        .get(realm, MapKey::world(0))
        .query(f)
        .await
        .expect("the map answers")
}

/// An auction of an axe in the goblins' market, by character 99.
fn axe(id: u32, expires_at: i64) -> Auction {
    Auction {
        id,
        market: 7,
        house: 7,
        item: ItemRow {
            guid: 800_000 + id,
            entry: AXE,
            count: 1,
            ..Default::default()
        },
        owner: 99,
        start_bid: 100,
        buyout: 1000,
        expires_at,
        ..Default::default()
    }
}

/// The bidder list looked each auction up in the client's list of ids with
/// a linear scan, under the realm's auctions lock: 16,000 ids against
/// 20,000 auctions held every auction house in the realm for seconds. The
/// ids are sorted, and searched so.
#[tokio::test]
async fn a_long_outbid_list_is_answered_at_once() {
    let realm = harness::realm_with(auction_data());
    let mut a = Client::connect(&realm, "A");
    a.enter("Alice", Race::Human, Class::Warrior).await;
    a.sees(auctioneer()).await;
    let later = mail::now() + 7200;
    {
        let mut auctions = realm.social.auctions.lock();
        for id in 1..=20_000 {
            auctions.auctions.insert(id, axe(id, later));
        }
    }
    let asked: Vec<u32> = (100_000..116_000).chain([7]).collect();
    a.clear();
    let started = Instant::now();
    a.send(CMSG_AUCTION_LIST_BIDDER_ITEMS {
        auctioneer: auctioneer(),
        start_from_page: 0,
        outbid_item_ids: asked,
    })
    .await;
    let bids = a
        .wait_for("SMSG_AUCTION_BIDDER_LIST_RESULT", |m| match m {
            ServerOpcodeMessage::SMSG_AUCTION_BIDDER_LIST_RESULT(l) => {
                Some(l.auctions.iter().map(|x| x.id).collect::<Vec<_>>())
            }
            _ => None,
        })
        .await;
    let took = started.elapsed();
    assert_eq!(bids, vec![7]);
    assert!(took < Duration::from_millis(500), "{took:?}");
}

/// Packets before this are handled: the name query is answered after them.
async fn handled(a: &mut Client) {
    a.send(CMSG_NAME_QUERY { guid: a.guid }).await;
    a.wait_for("SMSG_NAME_QUERY_RESPONSE", |m| match m {
        ServerOpcodeMessage::SMSG_NAME_QUERY_RESPONSE(_) => Some(()),
        _ => None,
    })
    .await;
}

/// A built-in channel's name with any zone after it ("General - 1",
/// "General - 2") made a channel that was never taken out, empty: one for
/// every packet, for good, each scanned at every zone change and logout.
/// An empty built-in channel goes as a custom one does, and the next join
/// makes it again.
#[tokio::test]
async fn an_empty_built_in_channel_goes() {
    let realm = harness::realm();
    let mut a = Client::connect(&realm, "A");
    a.enter("Alice", Race::Human, Class::Warrior).await;
    handled(&mut a).await;
    let before = realm.social.channels.lock().count();
    for i in 0..20 {
        let name = format!("General - {i}");
        a.send(CMSG_JOIN_CHANNEL {
            channel_name: name.clone(),
            channel_password: String::new(),
        })
        .await;
        a.send(CMSG_LEAVE_CHANNEL { channel_name: name }).await;
    }
    a.send(CMSG_JOIN_CHANNEL {
        channel_name: "Trade - Nowhere".into(),
        channel_password: String::new(),
    })
    .await;
    handled(&mut a).await;
    assert_eq!(realm.social.channels.lock().count(), before + 1);
    a.send(CMSG_LEAVE_CHANNEL {
        channel_name: "Trade - Nowhere".into(),
    })
    .await;
    handled(&mut a).await;
    assert_eq!(realm.social.channels.lock().count(), before);
}

async fn set_money(realm: &Arc<Realm>, g: Guid, money: u32) {
    on_map(realm, move |m| {
        if let Some(p) = m.players.get_mut(&g) {
            p.set_money(money);
        }
    })
    .await;
}

fn letter(to: &str, body: &str) -> CMSG_SEND_MAIL {
    CMSG_SEND_MAIL {
        mailbox: Guid::zero(),
        receiver: to.into(),
        subject: "A word".into(),
        body: body.into(),
        unknown1: 0,
        unknown2: 0,
        item: Guid::zero(),
        money: Gold::new(0),
        cash_on_delivery_amount: 0,
        unknown3: 0,
        unknown4: 0,
    }
}

async fn sent(a: &mut Client) -> u32 {
    a.wait_for("SMSG_SEND_MAIL_RESULT", |m| match m {
        ServerOpcodeMessage::SMSG_SEND_MAIL_RESULT(r) => matches!(
            r.action,
            SMSG_SEND_MAIL_RESULT_MailAction::Send {
                result2: SMSG_SEND_MAIL_RESULT_MailResultTwo::Ok
            }
        )
        .then_some(r.mail_id),
        _ => None,
    })
    .await
}

/// The text `c` is told for `id`.
async fn text_of(c: &mut Client, id: u32) -> String {
    c.clear();
    c.send(CMSG_ITEM_TEXT_QUERY {
        item_text_id: id,
        mail_id: id,
        unknown1: 0,
    })
    .await;
    c.wait_for("SMSG_ITEM_TEXT_QUERY_RESPONSE", |m| match m {
        ServerOpcodeMessage::SMSG_ITEM_TEXT_QUERY_RESPONSE(t) if t.item_text_id == id => {
            Some(t.text.clone())
        }
        _ => None,
    })
    .await
}

/// `CMSG_ITEM_TEXT_QUERY` answered any mail's body, and any letter's text,
/// to whoever asked its id: ids are sequential, so a client walking them
/// read every letter and auction invoice in the realm. A mail's body is
/// its receiver's to read, a letter's text its holder's.
#[tokio::test]
async fn a_mail_or_letter_is_read_only_by_its_reader() {
    let realm = harness::realm();
    let mut a = Client::connect(&realm, "A");
    let ga = a.enter("Alice", Race::Human, Class::Warrior).await;
    let mut b = Client::connect(&realm, "B");
    let gb = b.enter("Bob", Race::Human, Class::Warrior).await;
    let mut c = Client::connect(&realm, "C");
    c.enter("Carol", Race::Human, Class::Warrior).await;
    set_money(&realm, ga, 1000).await;
    a.send(letter("Bob", "meet me at the bridge")).await;
    let id = sent(&mut a).await;
    assert_eq!(text_of(&mut c, id).await, "", "not Carol's");
    assert_eq!(text_of(&mut a, id).await, "", "nor its sender's, sent");
    assert_eq!(text_of(&mut b, id).await, "meet me at the bridge");

    // Bob copies it onto a letter: its text is his, holding it.
    b.send(CMSG_MAIL_CREATE_TEXT_ITEM {
        mailbox: Guid::zero(),
        mail_id: id,
        mail_template_id: 0,
    })
    .await;
    let deadline = Instant::now() + Duration::from_secs(5);
    let text_id = loop {
        let held = on_map(&realm, move |m| {
            m.players[&gb]
                .items
                .iter()
                .find(|i| i.entry == mail::LETTER_ITEM)
                .map(|i| {
                    i.fields
                        .get_u32(crate::game::fields::ITEM_FIELD_ITEM_TEXT_ID)
                })
        })
        .await;
        if let Some(t) = held {
            break t;
        }
        assert!(Instant::now() < deadline, "no letter");
        tokio::time::sleep(Duration::from_millis(5)).await;
    };
    assert_ne!(text_id, id);
    assert_eq!(text_of(&mut c, text_id).await, "", "not Carol's");
    assert_eq!(text_of(&mut b, text_id).await, "meet me at the bridge");
}

/// A cash-on-delivery payment that expired untaken went back to the buyer,
/// who had the item too. It goes away, as mangos's
/// `ReturnOrDeleteOldMails` takes it; a plain mail with money still goes
/// back.
#[test]
fn an_expired_cod_payment_is_not_sent_back() {
    let realm = harness::realm();
    let now = mail::now();
    let (buyer, seller) = (11, 12);
    let expired = |flags: u32| mail::Mail {
        kind: mail::NORMAL,
        sender: buyer,
        receiver: seller,
        money: 500,
        deliver_at: now - 30 * mail::DAY,
        expires_at: now - 1,
        flags,
        ..Default::default()
    };
    let payment = mail::post(&realm, expired(mail::COD_PAYMENT));
    let plain = mail::post(&realm, expired(0));
    mail::sweep(&realm);
    let mails = realm.social.mail.lock();
    assert!(!mails.mails.contains_key(&payment), "the payment is gone");
    let back: Vec<u32> = mails
        .mails
        .values()
        .filter(|m| m.receiver == buyer)
        .map(|m| m.id)
        .collect();
    assert_eq!(back, vec![plain], "only the plain mail went back");
}

/// The sweep found a mail expired, let the lock go, and acted later on
/// whatever had that id: a mail its receiver had sent back meanwhile, with
/// 30 days more, was taken as one returned and expired, and deleted with
/// its item. Its expiry is read again.
#[test]
fn a_mail_sent_back_since_the_sweep_found_it_is_kept() {
    let realm = harness::realm();
    let now = mail::now();
    // As `send_back` leaves it: returned, 30 days from now.
    let id = mail::post(
        &realm,
        mail::Mail {
            kind: mail::NORMAL,
            sender: 12,
            receiver: 11,
            item: Some(ItemRow {
                guid: 900_001,
                entry: AXE,
                count: 1,
                ..Default::default()
            }),
            deliver_at: now,
            expires_at: now + 30 * mail::DAY,
            flags: mail::RETURNED,
            ..Default::default()
        },
    );
    let mut mails = realm.social.mail.lock();
    mail::expire(&realm, &mut mails, id, now);
    assert!(
        mails.mails.get(&id).is_some_and(|m| m.item.is_some()),
        "kept, item and all"
    );
}

/// `leader` invites `member` by `name`, who accepts.
async fn group(leader: &mut Client, member: &mut Client, name: &str) {
    leader.send(CMSG_GROUP_INVITE { name: name.into() }).await;
    member
        .wait_for("SMSG_GROUP_INVITE", |m| {
            matches!(m, ServerOpcodeMessage::SMSG_GROUP_INVITE(_)).then_some(())
        })
        .await;
    member.send(CMSG_GROUP_ACCEPT {}).await;
    member
        .wait_for("SMSG_GROUP_LIST", |m| match m {
            ServerOpcodeMessage::SMSG_GROUP_LIST(l) if !l.members.is_empty() => Some(()),
            _ => None,
        })
        .await;
}

/// The roster a group was sent as a member logged out was worked out with
/// them still online: it showed them connected (the raid UI's online flag
/// reads it) until the next roster change.
#[tokio::test]
async fn the_roster_at_a_logout_shows_the_member_offline() {
    let realm = harness::realm();
    let mut a = Client::connect(&realm, "A");
    a.enter("Alice", Race::Human, Class::Warrior).await;
    let mut b = Client::connect(&realm, "B");
    let gb = b.enter("Bob", Race::Human, Class::Warrior).await;
    let mut c = Client::connect(&realm, "C");
    c.enter("Carol", Race::Human, Class::Warrior).await;
    group(&mut a, &mut b, "Bob").await;
    group(&mut a, &mut c, "Carol").await;
    a.clear();
    b.send(CMSG_LOGOUT_REQUEST {}).await;
    harness::offline(&realm, gb).await;
    let bob_online = a
        .wait_for("SMSG_GROUP_LIST", |m| match m {
            ServerOpcodeMessage::SMSG_GROUP_LIST(l) => {
                l.members.iter().find(|m| m.guid == gb).map(|m| m.is_online)
            }
            _ => None,
        })
        .await;
    assert!(!bob_online, "Bob is shown offline");
}

/// Whether `c` is sent a roster naming `other` within a moment.
async fn sent_roster_with(c: &mut Client, other: Guid) -> bool {
    handled(c).await;
    c.gets(Duration::from_millis(200), |m| match m {
        ServerOpcodeMessage::SMSG_GROUP_LIST(l) => {
            l.members.iter().any(|m| m.guid == other).then_some(())
        }
        _ => None,
    })
    .await
    .is_some()
}

/// A player in a battleground's raid who formed or joined a group of their
/// own was sent its rosters, over the raid's on their client: only one
/// made away by `bg_joined` was kept off them. One who forms it (inviting)
/// and one who joins it (accepting) are away from it too.
#[tokio::test]
async fn a_group_made_in_a_battleground_leaves_its_raid_roster_alone() {
    use crate::game::social::groups;
    let realm = harness::realm();
    let mut a = Client::connect(&realm, "A");
    let ga = a.enter("Alice", Race::Human, Class::Warrior).await;
    let mut b = Client::connect(&realm, "B");
    let gb = b.enter("Bob", Race::Human, Class::Warrior).await;
    let mut c = Client::connect(&realm, "C");
    let gc = c.enter("Carol", Race::Human, Class::Warrior).await;
    let mut d = Client::connect(&realm, "D");
    let gd = d.enter("Dave", Race::Human, Class::Warrior).await;
    groups::bg_joined(&realm, ga, "Alice".into(), 1, 0);
    groups::bg_joined(&realm, gd, "Dave".into(), 2, 0);
    // Alice, in a match, invites Bob.
    group(&mut a, &mut b, "Bob").await;
    assert!(
        !sent_roster_with(&mut a, gb).await,
        "Alice keeps her raid's"
    );
    // Dave, in a match, accepts Carol's invite.
    c.send(CMSG_GROUP_INVITE {
        name: "Dave".into(),
    })
    .await;
    d.wait_for("SMSG_GROUP_INVITE", |m| {
        matches!(m, ServerOpcodeMessage::SMSG_GROUP_INVITE(_)).then_some(())
    })
    .await;
    d.send(CMSG_GROUP_ACCEPT {}).await;
    c.wait_for("Carol's roster", |m| match m {
        ServerOpcodeMessage::SMSG_GROUP_LIST(l) => {
            l.members.iter().any(|m| m.guid == gd).then_some(())
        }
        _ => None,
    })
    .await;
    assert!(!sent_roster_with(&mut d, gc).await, "Dave keeps his raid's");
}

/// `join_all` asked whether a player was queued under one lock, and queued
/// them under another: two joins at once (their own and their leader's
/// for the group, on two maps) both passed, and the player held two slots
/// for one battleground. Joins raced on threads queue them once.
#[test]
fn two_joins_at_once_queue_a_player_once() {
    use crate::game::battlegrounds::{self, Entrant};
    use crate::game::registry::Team;
    let realm = harness::realm();
    let warsong = 2;
    for round in 0..300u32 {
        let g = guid::player(10_000 + round);
        let who = [Entrant {
            guid: g,
            team: Team::Alliance,
            level: 20,
            deserter: false,
            inside: false,
        }];
        let start = std::sync::Barrier::new(4);
        let ok = std::thread::scope(|s| {
            let joins: Vec<_> = (0..4)
                .map(|_| {
                    s.spawn(|| {
                        start.wait();
                        battlegrounds::join_all(&realm, &who, warsong, 0).is_ok()
                    })
                })
                .collect();
            joins
                .into_iter()
                .filter_map(|j| j.join().ok())
                .filter(|ok| *ok)
                .count()
        });
        let held = realm
            .social
            .battlegrounds
            .lock()
            .slots(g)
            .iter()
            .filter(|(_, bg)| *bg == warsong)
            .count();
        assert_eq!((ok, held), (1, 1), "round {round}");
    }
}

/// `c`'s owner list from `from`: its ids and total.
async fn owned(c: &mut Client, from: u32) -> (Vec<u32>, u32) {
    c.clear();
    c.send(CMSG_AUCTION_LIST_OWNER_ITEMS {
        auctioneer: auctioneer(),
        list_from: from,
    })
    .await;
    c.wait_for("SMSG_AUCTION_OWNER_LIST_RESULT", |m| match m {
        ServerOpcodeMessage::SMSG_AUCTION_OWNER_LIST_RESULT(l) => Some((
            l.auctions.iter().map(|x| x.id).collect::<Vec<_>>(),
            l.total_amount_of_auctions,
        )),
        _ => None,
    })
    .await
}

/// The owner list was unpaged: a seller with a thousand auctions made a
/// frame past the largest one sent, and was sent nothing. It lists as many
/// as the client's cap holds, from where the client asks, with the true
/// total.
#[tokio::test]
async fn a_seller_with_many_auctions_is_sent_what_fits() {
    let realm = harness::realm_with(auction_data());
    let mut a = Client::connect(&realm, "A");
    let ga = a.enter("Alice", Race::Human, Class::Warrior).await;
    a.sees(auctioneer()).await;
    let later = mail::now() + 7200;
    {
        let mut auctions = realm.social.auctions.lock();
        for id in 1..=1000 {
            let mut x = axe(id, later);
            x.owner = guid::counter(ga);
            auctions.auctions.insert(id, x);
        }
    }
    let (first, total) = owned(&mut a, 0).await;
    assert_eq!(total, 1000);
    assert!((400..1000).contains(&first.len()), "{}", first.len());
    assert_eq!(first[0], 1);
    let (rest, total) = owned(&mut a, 900).await;
    assert_eq!(total, 1000);
    assert_eq!(rest, (901..=1000).collect::<Vec<_>>());
}

/// The instance sweep asked, for each save, whether any of the online
/// players was in it, under the copies' lock: saves times players lock
/// and clone operations every five seconds, 3 million at 1,000 saves and
/// 3,000 online. The copies in use are worked out once a sweep.
#[tokio::test]
async fn the_instance_sweep_looks_at_the_online_list_once() {
    use crate::game::conn::Outbound;
    use crate::game::instances::{self, InstanceSave};
    use crate::game::registry::{NameEntry, Online};
    let realm = harness::realm();
    let map = realm.maps.get(&realm, MapKey::world(0));
    for i in 0..3000u32 {
        let g = guid::player(50_000 + i);
        let name = realm.registry.add_name(NameEntry {
            guid: g,
            account: format!("ACC{i}").into(),
            name: format!("Bot{i}").into(),
            race: 1,
            class: 1,
            gender: 0,
            level: 1.into(),
        });
        let (session, _) = tokio::sync::mpsc::unbounded_channel();
        let o = Online::new(&name, 0, Outbound::detached().0, session, map.clone());
        realm.registry.go_online(Arc::new(o)).unwrap();
    }
    {
        let mut inst = realm.social.instances.lock();
        for id in 1..=1000 {
            inst.saves.insert(
                id,
                InstanceSave {
                    id,
                    map: 36,
                    touched_at: 0,
                    ..Default::default()
                },
            );
        }
    }
    let started = Instant::now();
    instances::sweep(&realm);
    let took = started.elapsed();
    assert!(realm.social.instances.lock().saves.is_empty(), "all stale");
    assert!(took < Duration::from_millis(50), "{took:?}");
}

/// The status byte of `of`'s full stats, as `asker` requests them.
async fn member_status(realm: &Arc<Realm>, asker: &mut Client, of: Guid) -> u8 {
    use crate::game::social::groups::SMSG_PARTY_MEMBER_STATS_FULL;
    on_map(realm, |m| {
        m.member_stats_at = m.now;
        crate::game::map::social::push_member_stats(m);
    })
    .await;
    asker.clear();
    asker
        .send(CMSG_REQUEST_PARTY_MEMBER_STATS { guid: of })
        .await;
    let full = asker
        .wait_frame("the full stats", SMSG_PARTY_MEMBER_STATS_FULL, |_| true)
        .await;
    // A packed GUID, the mask, then the status.
    let at = 1 + full[0].count_ones() as usize + 4;
    full[at]
}

/// `CMSG_REQUEST_PARTY_MEMBER_STATS` gave any grouped player's stats
/// (health, zone, position, auras) to whoever asked, an enemy too. A
/// member's are their group's; anyone else is told they are offline.
#[tokio::test]
async fn a_members_stats_are_for_their_group() {
    let realm = harness::realm();
    let mut a = Client::connect(&realm, "A");
    let ga = a.enter("Alice", Race::Human, Class::Warrior).await;
    let mut b = Client::connect(&realm, "B");
    b.enter("Bob", Race::Human, Class::Warrior).await;
    let mut c = Client::connect(&realm, "C");
    c.enter("Carol", Race::Human, Class::Warrior).await;
    group(&mut a, &mut b, "Bob").await;
    assert_eq!(
        member_status(&realm, &mut b, ga).await & 0x01,
        0x01,
        "Bob's to see"
    );
    assert_eq!(member_status(&realm, &mut c, ga).await, 0, "not Carol's");
}

/// `bg_joined` left a player's own group for the raid before it saw the
/// raid had no room: in no raid, they were away from their own group, and
/// heard nothing of it after. A full raid leaves them in their group.
#[tokio::test]
async fn a_full_raid_leaves_a_player_in_their_group() {
    use crate::game::social::groups;
    let realm = harness::realm();
    let mut b = Client::connect(&realm, "B");
    b.enter("Bob", Race::Human, Class::Warrior).await;
    let mut a = Client::connect(&realm, "A");
    let ga = a.enter("Alice", Race::Human, Class::Warrior).await;
    let mut c = Client::connect(&realm, "C");
    let gc = c.enter("Carol", Race::Human, Class::Warrior).await;
    group(&mut b, &mut a, "Alice").await;
    // A side's raid, full.
    for i in 0..40 {
        groups::bg_joined(&realm, guid::player(70_000 + i), "Bot".into(), 1, 0);
    }
    groups::bg_joined(&realm, ga, "Alice".into(), 1, 0);
    assert!(!realm.social.groups.lock().in_bg_raid(ga), "no room");
    a.clear();
    group(&mut b, &mut c, "Carol").await;
    assert!(sent_roster_with(&mut a, gc).await, "Alice hears of Carol");
}

/// An auction run out but not yet swept (up to five seconds) took a bid or
/// a buyout, and its seller could cancel one sold: outcomes the clock had
/// settled. It is over as `list` takes it: not found; one with a bid is
/// the bidder's.
#[tokio::test]
async fn an_auction_run_out_takes_no_bid_nor_cancel() {
    let realm = harness::realm_with(auction_data());
    let mut a = Client::connect(&realm, "A");
    let ga = a.enter("Alice", Race::Human, Class::Warrior).await;
    a.sees(auctioneer()).await;
    set_money(&realm, ga, 10_000).await;
    let over = mail::now() - 1;
    {
        let mut auctions = realm.social.auctions.lock();
        auctions.auctions.insert(1, axe(1, over));
        let mut mine = axe(2, over);
        mine.owner = guid::counter(ga);
        (mine.bidder, mine.bid) = (98, 100);
        auctions.auctions.insert(2, mine);
    }
    a.send(CMSG_AUCTION_PLACE_BID {
        auctioneer: auctioneer(),
        auction_id: 1,
        price: Gold::new(1000),
    })
    .await;
    let result = a
        .wait_for("SMSG_AUCTION_COMMAND_RESULT", |m| match m {
            ServerOpcodeMessage::SMSG_AUCTION_COMMAND_RESULT(r) => Some(r.action),
            _ => None,
        })
        .await;
    assert!(
        matches!(
            result,
            SMSG_AUCTION_COMMAND_RESULT_AuctionCommandAction::BidPlaced {
                result: SMSG_AUCTION_COMMAND_RESULT_AuctionCommandResult::ErrItemNotFound
            }
        ),
        "{result:?}"
    );
    a.send(CMSG_AUCTION_REMOVE_ITEM {
        auctioneer: auctioneer(),
        auction_id: 2,
    })
    .await;
    handled(&mut a).await;
    // What the sweep does meanwhile is no matter: the seller is sent no
    // cancel's mail (`item:property:5`), and paid no cut, and the bidder
    // paid nothing.
    let me = guid::counter(ga);
    let cancelled = realm
        .social
        .mail
        .lock()
        .mails
        .values()
        .any(|m| m.receiver == me && m.subject.ends_with(":5"));
    assert!(!cancelled, "not cancelled");
    let money = on_map(&realm, move |m| m.players[&ga].money()).await;
    assert_eq!(money, 10_000, "no buyout");
}

/// The money on a mail went to its taker whole, past the most a player may
/// hold, and what was past it was lost (the review's finding; the user's
/// call 6). What fits is taken and the rest left in the mail, in memory,
/// in the store and in the list the client is sent; with no room, nothing.
#[tokio::test]
async fn mail_money_past_the_cap_is_left_in_the_mail() {
    use crate::game::map::inventory::MAX_MONEY;
    type Two = SMSG_SEND_MAIL_RESULT_MailResultTwo;
    const GOLD: u32 = 10_000;
    let realm = harness::realm();
    let mut b = Client::connect(&realm, "B");
    let gb = b.enter("Bob", Race::Human, Class::Warrior).await;
    let id = mail::post(
        &realm,
        mail::Mail {
            kind: mail::NORMAL,
            sender: 99,
            receiver: guid::counter(gb),
            subject: "Takings".into(),
            money: 50 * GOLD,
            deliver_at: mail::now() - 1,
            expires_at: mail::now() + 30 * mail::DAY,
            ..Default::default()
        },
    );
    set_money(&realm, gb, MAX_MONEY - 10 * GOLD).await;
    async fn take(b: &mut Client, id: u32) -> Two {
        b.clear();
        b.send(CMSG_MAIL_TAKE_MONEY {
            mailbox: Guid::zero(),
            mail_id: id,
        })
        .await;
        b.wait_for("SMSG_SEND_MAIL_RESULT", |m| match m {
            ServerOpcodeMessage::SMSG_SEND_MAIL_RESULT(r) => match r.action {
                SMSG_SEND_MAIL_RESULT_MailAction::MoneyTaken { result2 } => Some(result2),
                _ => None,
            },
            _ => None,
        })
        .await
    }
    let r = take(&mut b, id).await;
    assert!(matches!(r, Two::Ok), "{r:?}");
    let listed = b
        .wait_for("SMSG_MAIL_LIST_RESULT", |m| match m {
            ServerOpcodeMessage::SMSG_MAIL_LIST_RESULT(l) => l
                .mails
                .iter()
                .find(|m| m.message_id == id)
                .map(|m| m.money.as_int()),
            _ => None,
        })
        .await;
    assert_eq!(listed, 40 * GOLD, "the list sent shows what is left");
    let money = on_map(&realm, move |m| m.players[&gb].money()).await;
    assert_eq!(money, MAX_MONEY, "Bob takes what fits");
    let kept = realm.social.mail.lock().mails[&id].money;
    assert_eq!(kept, 40 * GOLD, "the rest stays in the mail");
    let stored = realm
        .store
        .record(mail::KIND_MAIL, u64::from(id))
        .await
        .expect("the mail stored");
    let stored: mail::Mail = serde_json::from_str(&stored).expect("a mail");
    assert_eq!(stored.money, 40 * GOLD, "and in the store");

    // At the cap: nothing taken, an error.
    let r = take(&mut b, id).await;
    assert!(matches!(r, Two::ErrInternalError), "{r:?}");
    assert_eq!(realm.social.mail.lock().mails[&id].money, 40 * GOLD);
}

/// Groups were deleted only as their roster fell to one: a group whose
/// members never came back stayed in memory and in the store for good,
/// and the sweep looked at it every five seconds (the review's finding;
/// the user's call 7). A group with no member online for `[groups]
/// expire_offline_hours` (24) goes; one a member came back to before then
/// stays. The sweep's clock is skipped ahead, not waited on.
#[tokio::test]
async fn a_group_with_no_one_online_for_a_day_is_deleted() {
    use crate::game::social::groups::{self, KIND_GROUP};
    const HOUR: i64 = 3600;
    let realm = harness::realm();
    let mut a = Client::connect(&realm, "A");
    let ga = a.enter("Alice", Race::Human, Class::Warrior).await;
    let mut b = Client::connect(&realm, "B");
    let gb = b.enter("Bob", Race::Human, Class::Warrior).await;
    group(&mut a, &mut b, "Bob").await;
    let id = realm.social.groups.lock().group_of(ga).expect("grouped").id;
    let kept = |realm: &Arc<Realm>| realm.social.groups.lock().get(id).is_some();
    async fn stored(realm: &Arc<Realm>, id: u32) -> Option<String> {
        on_map(realm, |_| ()).await;
        realm.store.record(KIND_GROUP, u64::from(id)).await
    }
    assert!(stored(&realm, id).await.is_some(), "the group is stored");

    // With someone online, never.
    groups::expire_empty(&realm, mail::now() + 100 * HOUR);
    assert!(kept(&realm), "kept while Alice and Bob are on");

    a.disconnect();
    harness::offline(&realm, ga).await;
    b.disconnect();
    harness::offline(&realm, gb).await;
    let gone_at = mail::now();
    groups::expire_empty(&realm, gone_at + 23 * HOUR);
    assert!(kept(&realm), "kept within the day");

    // Bob back within the day keeps it, past the day.
    let mut b = Client::connect(&realm, "B");
    b.login(gb).await;
    groups::expire_empty(&realm, gone_at + 25 * HOUR);
    assert!(kept(&realm), "Bob's return keeps it");
    b.disconnect();
    harness::offline(&realm, gb).await;
    let back_at = mail::now();
    groups::expire_empty(&realm, back_at + 23 * HOUR);
    assert!(kept(&realm), "a day counted from Bob's going again");

    // A day from the last one going: gone, in memory and in the store.
    groups::expire_empty(&realm, back_at + 24 * HOUR);
    assert!(!kept(&realm), "deleted a day after");
    assert!(
        realm.social.groups.lock().group_of(ga).is_none(),
        "Alice is in none"
    );
    assert!(stored(&realm, id).await.is_none(), "and out of the store");
}

/// Review 7's #2: a group's last one online who leaves it, rather than
/// logs out, leaves it empty too. Only a logout marked a group empty, so
/// one whose others had gone and whose last online member then left it
/// (/leave, or was put out) was never marked, and stayed in memory and the
/// store until a restart.
#[tokio::test]
async fn a_group_left_by_its_last_one_online_is_deleted_a_day_on() {
    use crate::game::social::groups::{self, KIND_GROUP};
    const HOUR: i64 = 3600;
    let realm = harness::realm();
    let mut a = Client::connect(&realm, "A");
    let ga = a.enter("Alice", Race::Human, Class::Warrior).await;
    let mut b = Client::connect(&realm, "B");
    let gb = b.enter("Bob", Race::Human, Class::Warrior).await;
    let mut c = Client::connect(&realm, "C");
    let gc = c.enter("Cara", Race::Human, Class::Warrior).await;
    group(&mut a, &mut b, "Bob").await;
    group(&mut a, &mut c, "Cara").await;
    let id = realm.social.groups.lock().group_of(ga).expect("grouped").id;
    b.disconnect();
    harness::offline(&realm, gb).await;
    c.disconnect();
    harness::offline(&realm, gc).await;

    a.send(CMSG_GROUP_DISBAND {}).await;
    let deadline = Instant::now() + harness::WAIT;
    while realm.social.groups.lock().group_of(ga).is_some() {
        assert!(Instant::now() < deadline, "Alice never left");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let left_at = mail::now();
    assert!(
        realm.social.groups.lock().get(id).is_some(),
        "Bob and Cara's group stays"
    );

    groups::expire_empty(&realm, left_at + 23 * HOUR);
    assert!(realm.social.groups.lock().get(id).is_some(), "kept within the day");
    groups::expire_empty(&realm, left_at + 25 * HOUR);
    assert!(
        realm.social.groups.lock().get(id).is_none(),
        "deleted a day after its last one online left it"
    );
    on_map(&realm, |_| ()).await;
    assert!(
        realm.store.record(KIND_GROUP, u64::from(id)).await.is_none(),
        "and out of the store"
    );
}

/// Group commands from a battleground act on the group the player is in
/// there, its raid, as mangos's handlers take `GetGroup()` (the user's
/// call 8): a raid's leader hands the raid's lead, not their own group's.
/// No one is put out of a group from a battleground, their own one
/// neither: mangos's `CanUninviteFromGroup` asks whether they lead the
/// raid ("not leader"), then refuses them as in a battleground ("not in
/// group"). wvs said "not leader" to the raid's leader too.
#[tokio::test]
async fn a_kick_from_a_battleground_leaves_ones_own_group_alone() {
    use crate::game::social::groups;
    type R = PartyResult;
    let realm = harness::realm();
    let mut a = Client::connect(&realm, "A");
    let ga = a.enter("Alice", Race::Human, Class::Warrior).await;
    let mut b = Client::connect(&realm, "B");
    let gb = b.enter("Bob", Race::Human, Class::Warrior).await;
    let mut c = Client::connect(&realm, "C");
    let gc = c.enter("Carol", Race::Human, Class::Warrior).await;
    group(&mut a, &mut b, "Bob").await;
    let own = realm.social.groups.lock().group_of(ga).expect("grouped").id;
    // Alice into a match's raid, its leader; Carol after her.
    groups::bg_joined(&realm, ga, "Alice".into(), 1, 0);
    groups::bg_joined(&realm, gc, "Carol".into(), 1, 0);
    async fn kick(c: &mut Client, name: &str) -> R {
        c.clear();
        c.send(CMSG_GROUP_UNINVITE { name: name.into() }).await;
        c.wait_for("SMSG_PARTY_COMMAND_RESULT", |m| match m {
            ServerOpcodeMessage::SMSG_PARTY_COMMAND_RESULT(r) => Some(r.result),
            _ => None,
        })
        .await
    }
    assert_eq!(kick(&mut a, "Bob").await, R::NotInGroup, "Alice, in a match");
    assert_eq!(kick(&mut c, "Alice").await, R::NotLeader, "Carol leads nothing");
    {
        let groups = realm.social.groups.lock();
        let mine = groups.get(own).expect("Alice's own group");
        assert!(mine.is_member(gb), "Bob stays in Alice's group");
        assert!(groups.original_of(ga).is_some_and(|g| g.id == own));
    }
    // The lead handed from the match goes with the raid's.
    a.send(CMSG_GROUP_SET_LEADER { guid: gc }).await;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let led = realm.social.groups.lock().group_of(gc).map(|g| g.leader);
        if led == Some(gc) {
            break;
        }
        assert!(Instant::now() < deadline, "the raid's lead to Carol");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(
        realm.social.groups.lock().get(own).map(|g| g.leader),
        Some(ga),
        "Alice still leads her own group"
    );
}

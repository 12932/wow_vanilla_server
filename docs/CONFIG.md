# Configuration

The server's settings are `config.toml`, in its working directory, with the environment over it. Every key has a
default in the code, so a missing file, or one that sets a single key, is fine.
[config.example.toml](../config.example.toml) has every key at its default, with its range and meaning; it is
generated, and a test fails when it drifts. Deployment settings that aren't keys stay environment variables of their
own: `WOW_REALM_ADDRESS` (the realm list's `host:port`), `WOW_TRACY` (`1` starts the Tracy profiler), `WVS_STATS_FILE` (a load test's numbers, a JSON line a second, [PROFILING.md](PROFILING.md)) and `RUST_LOG`
(the log's filter, below). No `.env` file is read: set them in the environment the server starts in.

## Precedence

1. The code's defaults (`src/config.rs`).
2. `config.toml`, over them.
3. The environment, over the file: `WVS__SECTION__KEY=value`, the process's own.

`WVS__RATES__XP_KILL=2` sets `[rates] xp_kill`; `WVS__VISIBILITY__BATTLEGROUND_YARDS=400` sets `[visibility]
battleground_yards`. The section and key are case-insensitive. A value is read as its key's type: a number, `true` or
`false` (or `1`, `0`, `yes`, `no`, `on`, `off`), a string as it is (no quotes needed), and a list or table as TOML
writes it (`WVS__WORLD__RESERVED_NAMES='["Thrall", "Jaina"]'`). A key in a table goes one level further:
`WVS__ACCOUNTS__GM__ADMIN=3` and `WVS__GM__COMMAND_LEVELS__KICK=2`.

## Checks

The config is checked once, at load, and again at each reload.

- **Unknown keys are errors:** an unknown section or key in the file, and an unknown `WVS__` variable, stop the
  server with a message that names it. A value of the wrong type does too.
- **Ranges:** a number outside its key's range is clamped to the nearest end, and a warning names the key, its range
  and the value used: `[visibility] continents_yards = 20000 is outside its range, 1 to 16384: using 16384`.
- **Across keys:** `[players] start_level` and `[gm] start_level` are at most `[players] max_level`. A level in
  `[gm] command_levels` above 3 is refused.

## Paths on Windows

In `config.toml` a double-quoted string takes escapes, so a Windows path in one is an error and the server stops
with it: `data_dir = "C:\Games\WoW\db"` and `"C:\Users\..."` don't read (`\G` and `\U` aren't escapes TOML has).
Worse, one whose backslashes all happen to be escapes reads as another path: `"C:\temp\bin"` has a tab and a
backspace in it. Write a path one of these ways:

- in single quotes, where a backslash is itself: `data_dir = 'C:\Games\WoW\db'`;
- with forward slashes, which Windows takes too: `data_dir = "C:/Games/WoW/db"`;
- with each backslash doubled: `data_dir = "C:\\Games\\WoW\\db"`.

This goes for every key that is a path: `[world] characters_db`, `data_dir`, `nav_dir` and `terrain_dir`, and
`[record] dir`. From the environment a path is taken as it is: `WVS__WORLD__DATA_DIR=C:\Games\WoW\db`.

## The log's filter

`RUST_LOG` picks what the log shows. Unset (or empty), it is `info,landmark=off,wow_mpq=warn`: everything at `info`
and above, without Recast's complaints (`landmark`, thousands in a navmesh build) and the archives' notes (`wow_mpq`)
below `warn`. Set, it is a comma-separated list of:

- `target=level`: a target is a module path's prefix, so `wow_vanilla_server::game::map=debug` is the maps and
  everything in them;
- at most one bare `level`, for every other target;

where a level is `trace`, `debug`, `info`, `warn`, `error` or `off`. For example
`RUST_LOG=warn,wow_vanilla_server::game::session=debug`. The longest target that matches decides. This is
`tracing-subscriber`'s `Targets` syntax: no span or field filters (`target[span]=level`, `{field}`) and no regular
expressions, which are `env-filter`'s and aren't built in. A filter that doesn't read (`wow_vanilla_server=loud`) is
reported on stderr at start, and the default used.

## Printing it

`wow_vanilla_server --print-config` prints the effective config (the defaults, the file, the environment) as
commented TOML: every key with its value, default, range, whether a reload changes it, its mangos name and its
meaning. The output reads back to the same config. `--print-config --defaults` prints the reference, which is
`config.example.toml`:

```sh
cargo run --bin wow_vanilla_server -- --print-config --defaults > config.example.toml
```

## Hot reload

`.reload config` (GM level 3) and SIGHUP (on Unix) read `config.toml` and the environment again, off the maps'
threads. The environment is the process's own, as it started: a variable can't be changed from outside a running
process. A config that doesn't load is reported and changes nothing. So is a file missing or empty while the running
settings aren't the defaults: at a reload that is a file gone, or one an editor has truncated to write it. Otherwise:

- **What changes live:** every key marked *live* below takes its new value. These are the rates, distances, timers,
  the MOTD, new characters' settings, the quest givers' grey "!", chat, the instances', battleground, events, arena,
  anticheat and GM settings.
- **How:** the realm keeps its settings as an `Arc` behind a lock, with a counter a reload bumps. A map looks at the
  counter at the start of each update (one atomic load) and takes the settings again only when it moved
  (`Map::cfg`), so a reload is seen whole, between updates, never mid-step. Code outside a map reads
  `Realm::config()`, a read lock and an `Arc` clone.
- **What needs a restart:** keys marked *restart*: the network's limits, the paths, the character store, the realm's
  name, the accounts, the level cap, the PvP realm type, the honor week, the start position and world PvP (each
  continent's is set up as its map starts). A reload leaves them as they run.
- **The reply:** the command says which keys changed and which of those need a restart:
  `Config reloaded: [rates] xp_kill. Needs a restart: [world] characters_db.` SIGHUP logs the same.

## Compatibility

Keys that moved are still read at their old places, from the file and from the environment:

| Old | New |
|---|---|
| `[world] visibility_yards` | `[visibility] continents_yards` and `[visibility] instances_yards` |
| `[world] battleground_visibility_yards` | `[visibility] battleground_yards` |
| `[world] max_characters_per_account` | `[players] characters_per_realm` |
| `[world] pvp_realm` | `[players] pvp_realm` |

The old name is logged with its new one. Setting both the old and the new name is an error, since which value is
meant isn't clear. Every other key that shipped stayed where it was.

## mangos names

Where mangos-classic has the same setting (`mangosd.conf`, read in `World.cpp`), the key is mangos's name in snake
case, less what its section already says: `Rate.XP.Kill` is `[rates] xp_kill`, `Corpse.Decay.ELITE` is `[creatures]
corpse_decay_elite`, `StartPlayerLevel` is `[players] start_level`. The tables below and `config.example.toml` give
the mangos key for each. A default that differs from mangos's keeps this server's behaviour, and the key's meaning
says so (`[visibility] battleground_yards` is 400 here and 533 in mangos).

## Sections and keys

*Live* keys change at a reload; *restart* keys need a restart.

### `[server]`

The server's process.

| Key | Meaning | Default | Range | Reload | mangos |
|---|---|---|---|---|---|
| `nice` | The server's niceness at start-up, -20 (the most CPU) to 19, on its every thread. Under 0 it needs the right (`CAP_SYS_NICE`: `setcap cap_sys_nice+ep`, a `nice` limit in limits.conf, systemd's `Nice=`); refused, it is logged and the server runs as started. With `sched_autogroup` on (as on many desktops), it weighs the server only against the rest of its session. | `0` | -20 to 19, clamped | restart |  |

### `[network]`

Connections: queues, timeouts and limits.

| Key | Meaning | Default | Range | Reload | mangos |
|---|---|---|---|---|---|
| `outbound_channel_bytes` | Bytes a client's outbound queue may hold; a client that falls further behind is disconnected, not sent a partial world. | `4194304` | 65536 to 1073741824, clamped | restart |  |
| `handshake_timeout_secs` | Seconds every read of the login and the world handshake must arrive within. | `10` | 1 to 600, clamped | restart |  |
| `client_idle_timeout_secs` | Seconds a client may send nothing before it is disconnected. Clients ping every 30. Counted on the world's clock: the most is the default's two minutes of real time at the clock's most speed. | `120` | 10 to 12000, clamped | restart |  |
| `max_pending_connections` | Connections still in the login or the world handshake, at most. | `1024` | 1 to 1000000, clamped | restart |  |
| `max_packets_per_sec` | Packets a client may send a second, sustained (three seconds' worth at once); a client that floods is disconnected. | `100` | 10 to 100000, clamped | restart |  |
| `max_queries_per_sec` | Read-only queries (names, creatures, objects, items, quests, texts, times) a client may send a second, sustained (three seconds' worth at once), apart from the packets: a client walking into a crowd asks after everyone in it at once. One that floods them is disconnected. | `1000` | 10 to 1000000, clamped | restart |  |
| `max_queued_packets` | Packets of a client's that may wait for its map at once. One more is not read from the client until the map has taken one: a map that falls behind holds its clients back, rather than queueing without end (a heartbeat waiting with nothing behind it is replaced by the client's next, and takes no more room). | `64` | 8 to 65536, clamped | restart |  |
| `memory_guard_fraction` | The share of the machine's memory (its RAM, or the cgroup's limit if less) past which the server stops reading its clients until it is a twentieth under: back-pressure on the whole, as `max_queued_packets` is on each, never a crash. Logged as it engages and lets go. It holds `memory_guard_most_held_secs` at most: if the memory hasn't come down by then (a steady state over the line, not queues), it lets go, says so at `error`, and rests `memory_guard_rest_secs`, twice as long each time again up to `memory_guard_rest_max_secs`, before it may engage again. 0 never stops. | `0.8` | 0 to 1, clamped | live |  |
| `memory_guard_most_held_secs` | Seconds the memory guard holds the clients back at most: if the memory hasn't come down by then (a steady state over the line, not queues), it lets go, says so at `error`, and rests. | `30` | 1 to 3600, clamped | live |  |
| `memory_guard_rest_secs` | Seconds the memory guard rests the first time it gives up, before it may engage again; each time again, twice as long. | `60` | 1 to 86400, clamped | live |  |
| `memory_guard_rest_max_secs` | Seconds the memory guard's rest doubles up to (at least `memory_guard_rest_secs`). | `600` | 1 to 86400, clamped | live |  |
| `max_overspeed_pings` | Pings a client may send in a row each less than 27 seconds after the last (the client pings every 30) before it is disconnected; 0 never disconnects. | `2` | 0 to 1000, clamped | restart | `MaxOverspeedPings` |
| `auth_address` | Where the login server listens, `ip:port`. Every interface by default (decision 53); `127.0.0.1:3724` keeps it to this machine, as a load test should. | `"0.0.0.0:3724"` | any | restart | |
| `world_address` | Where the world server listens, `ip:port`. Without `WOW_REALM_ADDRESS`, the realm list sends clients to `localhost` on its port. | `"0.0.0.0:8085"` | any | restart | |
| `broadcast_batch_ms` | Milliseconds a map may keep players' movement before it sends it on, gathering what each client is sent into one write: a crowd's packets cost far less so, a little later. Each map's window starts here (within `broadcast_batch_min_ms` and `broadcast_batch_max_ms`) and follows its thread's load. 0 sends each burst of movement as it is handled. | `10` | 0 to 50, clamped | live | |
| `broadcast_batch_min_ms` | The least a map's window goes to, quiet (10: no smaller than the fixed window was, so a quiet server spends no more CPU; lower it for less latency at the cost of CPU). With `broadcast_batch_max_ms` equal to it, the window is fixed there. | `10` | 0 to 50, clamped | live | |
| `broadcast_batch_max_ms` | The most a map's window goes to, loaded (at least `broadcast_batch_min_ms`). | `40` | 0 to 50, clamped | live | |
| `broadcast_batch_busy_high` | The share of its thread's time a map's updates and events take (smoothed over a second) past which its window doubles, at most once a second, up to `broadcast_batch_max_ms`. | `0.9` | 0 to 1, clamped | live | |
| `broadcast_batch_busy_low` | The share under which (the server's CPU under `broadcast_batch_cpu_low` too) a map's window halves, at most once a second, down to `broadcast_batch_min_ms` (at most `broadcast_batch_busy_high`). Between, it holds. | `0.6` | 0 to 1, clamped | live | |
| `broadcast_batch_mailbox` | Events waiting in a map's mailbox (smoothed over a second) past which it counts as busy whatever its share. 0: never. | `2000` | 0 to 1000000, clamped | live | |
| `broadcast_batch_cpu_high` | The server's CPU (its time over the cores it may run on, smoothed over a second) past which each map's window doubles, at most once a second: a short window costs the clients' writers, on the other threads, more than the map's. 1: never. | `0.85` | 0 to 1, clamped | live | |
| `broadcast_batch_cpu_low` | The server's CPU under which (the map's thread under `broadcast_batch_busy_low` too) a map's window may halve (at most `broadcast_batch_cpu_high`). | `0.5` | 0 to 1, clamped | live | |

### `[world]`

The world: saves, the message of the day, the character store and the data's paths.

| Key | Meaning | Default | Range | Reload | mangos |
|---|---|---|---|---|---|
| `save_interval_secs` | Seconds between saves of each online character. | `300` | 10 to 86400, clamped | live | `PlayerSave.Interval` |
| `characters_db` | The character store (with the accounts in it). A Windows path as `data_dir`'s: in single quotes, or with forward slashes. | `"characters.sqlite"` |  | restart |  |
| `data_dir` | The directory with `vmangos.sqlite` and `dbc.sqlite`, as Thistle Tea exports them; `data/db` if unset and there. The server won't start on data that is missing or doesn't load; without any, the world is empty, and only for a store with no characters. A Windows path goes in single quotes (`'C:\Games\WoW\db'`) or with forward slashes (`"C:/Games/WoW/db"`): in double quotes TOML reads a backslash as an escape, and the config is refused (or, with `\t` and the like, the path is another). | `unset` |  | restart | `DataDir` |
| `nav_dir` | A rustigator bake, the directory with `Azeroth.map`; `data/nav` if unset and there. Without it creatures walk straight lines and zones come from the client. A Windows path as `data_dir`'s: in single quotes, or with forward slashes. | `unset` |  | restart |  |
| `terrain_dir` | Thistle Tea's terrain tiles (`nix run .#terrain-data`); `data/terrain` if unset and there. Without them liquids have no kind outside WMOs: no deep-sea fatigue, no lava in the open. A Windows path as `data_dir`'s: in single quotes, or with forward slashes. | `unset` |  | restart |  |
| `tile_unload_secs` | Seconds a navmesh or terrain tile is kept with no player or awake creature near it and nothing asking about it; then it is let go, and read again if it is needed. 0 keeps every tile read. | `300` | 0 to 86400, clamped | live | `GridCleanUpDelay` |
| `worldport_ack_timeout_secs` | Seconds a client sent to another map (`SMSG_NEW_WORLD`) has to say it has loaded it (`MSG_MOVE_WORLDPORT_ACK`) before it is disconnected, its player saved and taken out of the world, as at a kick. A client loading a big map takes 10 to 30. 0 never disconnects (mangos has no such kick). | `60` | 0 to 3600, clamped | live |  |
| `motd` | Shown to every player at login. The server's version and commit (`0.1.35 (c31f3df)`) follow it; empty, neither is sent. | `"Welcome to wow_vanilla_server."` |  | live | `Motd` |
| `reserved_names` | Names no character may take. | `[]` |  | restart |  |
| `petition_signatures` | Signatures a guild charter needs. | `9` | 0 to 9, clamped | live | `MinPetitionSigns` |
| `mail_delay_secs` | Seconds mail with money or an item takes between accounts. | `3600` | 0 to 2592000, clamped | live | `MailDeliveryDelay` |
| `honor_reset_weekday` | The weekday honor is ranked on, each week: 1 Monday to 7 Sunday (Tuesday, as Thistle Tea). | `2` | 1 to 7, clamped | restart |  |
| `min_honor_kills` | Honorable kills a week needs to be ranked at its end. | `15` | 1 to 10000, clamped | live | `MinHonorKills` |
| `max_who_list_returns` | The most players a `/who` lists (the client shows 50 at most). | `49` | 1 to 49, clamped | live | `MaxWhoListReturns` |
| `weather` | Zones' weather changes: rain, snow and storms, by the season. Off, the weather is fine everywhere but where a GM set it for good. | `true` |  | live | `ActivateWeather` |
| `weather_change_secs` | Seconds between a zone's rolls for a change of weather. | `600` | 10 to 86400, clamped | live | `ChangeWeatherInterval` |
| `auction_deposit_min` | The least deposit an auction takes, in copper. | `0` | 0 to 2147483647, clamped | live | `Auction.Deposit.Min` |
| `realm_name` | The realm's name in the realm list. | `"Location Realm"` |  | restart |  |
| `parallel_moves` | A burst of players' movement packets is checked and taken across the visibility's threads (`[visibility] refresh_threads`), each mover's packets in their order, and what they tell the map done on its thread in the order they came: the same as one by one. Off, one by one on the map's thread: on four cores the threads' hand-off cost more than the checks it took off the map's (docs/PERFORMANCE.md). | `false` |  | live |  |

### `[visibility]`

How far players see, in yards (further costs the server more and the client more), and what working it out may take.

| Key | Meaning | Default | Range | Reload | mangos |
|---|---|---|---|---|---|
| `continents_yards` | On the continents. | `100.0` | 1 to 16384, clamped | live | `Visibility.Distance.Continents` |
| `instances_yards` | In dungeons and raids. | `170.0` | 1 to 16384, clamped | live | `Visibility.Distance.Instances` |
| `battleground_yards` | In battlegrounds: further, so a battle's far side is in view. | `400.0` | 1 to 16384, clamped | live | `Visibility.Distance.BGArenas` |
| `flight_yards` | On a flight master's gryphon or wyvern: further, as the land goes by below. Back to the map's own on landing. | `400.0` | 1 to 16384, clamped | live |  |
| `refresh_budget_ms` | How long a map's update may spend on visibility's refreshes, in milliseconds: past it the rest wait for the next update (20 a second), oldest first, so a crowd moving in step can't stall a map. A chunk of refreshes is sized to what is left of it, at what a refresh cost in the last (16 to 128), and stops where the budget runs out; at least one refresh is done each update, and with 0 a whole chunk (128). | `10` | 0 to 1000, clamped | live |  |
| `refresh_threads` | Threads that work out visibility's refreshes for the maps, read only, before each map applies them, and compress the update's packets no two clients share (a crowd's creates); 1 does both on the map's own thread, 0 takes the machine's cores, up to 8. | `0` | 0 to 64, clamped | restart |  |
| `distant_move_yards` | Past these yards from a player who moves, those who see them get only every `distant_move_every`th of their heartbeats (a start, a stop, a jump, a turn or a landing always): fewer packets for a crowd's far side. 0 sends every heartbeat to everyone, as 1.12's servers do. | `0.0` | 0 to 16384, clamped | live |  |
| `distant_move_every` | Of a mover's heartbeats, the share an observer past `distant_move_yards` gets: one in this many. 1 is every one. | `1` | 1 to 100, clamped | live |  |

### `[chat]`

Chat: how far it carries, and the flood control. GMs aren't muted.

| Key | Meaning | Default | Range | Reload | mangos |
|---|---|---|---|---|---|
| `say_yards` | Yards a say carries, players' and creatures'. | `25.0` | 1 to 500, clamped | live | `ListenRange.Say` |
| `yell_yards` | Yards a yell carries, and a boss's emote. | `300.0` | 1 to 1000, clamped | live | `ListenRange.Yell` |
| `text_emote_yards` | Yards an emote (`/wave`) carries. | `25.0` | 1 to 500, clamped | live | `ListenRange.TextEmote` |
| `flood_message_count` | Lines in a row, each within `flood_message_delay_secs` of the last, that mute a player; 0 never mutes. | `10` | 0 to 1000, clamped | live | `ChatFlood.MessageCount` |
| `flood_message_delay_secs` | Seconds within which a line follows the last to count towards a flood. | `1` | 1 to 60, clamped | live | `ChatFlood.MessageDelay` |
| `flood_mute_secs` | Seconds a flooding player is muted. | `10` | 1 to 86400, clamped | live | `ChatFlood.MuteTime` |

### `[rates]`

Multipliers on what players earn, regenerate and pay, and the skill-ups' sizes and chances. 1 is 1.12's own.

| Key | Meaning | Default | Range | Reload | mangos |
|---|---|---|---|---|---|
| `xp_kill` | XP from kills. | `1.0` | 0 to 100, clamped | live | `Rate.XP.Kill` |
| `xp_quest` | XP from quests. | `1.0` | 0 to 100, clamped | live | `Rate.XP.Quest` |
| `xp_explore` | XP from discovering an area. | `1.0` | 0 to 100, clamped | live | `Rate.XP.Explore` |
| `drop_item_poor` | The drop chance of poor (grey) items. | `1.0` | 0 to 100, clamped | live | `Rate.Drop.Item.Poor` |
| `drop_item_normal` | The drop chance of normal (white) items. | `1.0` | 0 to 100, clamped | live | `Rate.Drop.Item.Normal` |
| `drop_item_uncommon` | The drop chance of uncommon (green) items. | `1.0` | 0 to 100, clamped | live | `Rate.Drop.Item.Uncommon` |
| `drop_item_rare` | The drop chance of rare (blue) items. | `1.0` | 0 to 100, clamped | live | `Rate.Drop.Item.Rare` |
| `drop_item_epic` | The drop chance of epic (purple) items. | `1.0` | 0 to 100, clamped | live | `Rate.Drop.Item.Epic` |
| `drop_item_legendary` | The drop chance of legendary (orange) items. | `1.0` | 0 to 100, clamped | live | `Rate.Drop.Item.Legendary` |
| `drop_item_artifact` | The drop chance of artifacts. | `1.0` | 0 to 100, clamped | live | `Rate.Drop.Item.Artifact` |
| `drop_item_referenced` | The chance a table's reference to another table is rolled. | `1.0` | 0 to 100, clamped | live | `Rate.Drop.Item.Referenced` |
| `drop_item_quest` | The drop chance of quest items, for those on the quest. | `1.0` | 0 to 100, clamped | live | `Rate.Drop.Item.Quest` |
| `drop_money` | Money dropped by creatures and found in chests. | `1.0` | 0 to 100, clamped | live | `Rate.Drop.Money` |
| `honor` | Honor from kills and battlegrounds (a dishonorable kill costs what it costs). | `1.0` | 0 to 100, clamped | live | `Rate.Honor` |
| `reputation_gain` | Reputation gained from kills, quests and spells (losses are as they are). | `1.0` | 0 to 100, clamped | live | `Rate.Reputation.Gain` |
| `rest_in_game` | Rested XP earned resting in game. | `1.0` | 0 to 100, clamped | live | `Rate.Rest.InGame` |
| `rest_offline_in_tavern_or_city` | Rested XP earned logged out in an inn or a city. | `1.0` | 0 to 100, clamped | live | `Rate.Rest.Offline.InTavernOrCity` |
| `rest_offline_in_wilderness` | Rested XP earned logged out elsewhere (a quarter of an inn's at 1). | `1.0` | 0 to 100, clamped | live | `Rate.Rest.Offline.InWilderness` |
| `respawn_time` | Creatures' respawn times (each at least five seconds). | `1.0` | 0 to 100, clamped | live |  |
| `skill_gain_crafting` | Points a crafting skill rises by at a skill-up. | `1` | 1 to 100, clamped | live | `SkillGain.Crafting` |
| `skill_gain_gathering` | Points a gathering skill (herbalism, mining, skinning, lockpicking) rises by at a skill-up. | `1` | 1 to 100, clamped | live | `SkillGain.Gathering` |
| `skill_gain_weapon` | Points a weapon skill rises by at a skill-up. | `1` | 1 to 100, clamped | live | `SkillGain.Weapon` |
| `skill_gain_defense` | Points defense rises by at a skill-up. | `1` | 1 to 100, clamped | live | `SkillGain.Defense` |
| `skill_chance_orange` | The chance, in percent, an orange recipe raises its skill. | `100` | 0 to 100, clamped | live | `SkillChance.Orange` |
| `skill_chance_yellow` | The chance, in percent, a yellow recipe raises its skill. | `75` | 0 to 100, clamped | live | `SkillChance.Yellow` |
| `skill_chance_green` | The chance, in percent, a green recipe raises its skill. | `25` | 0 to 100, clamped | live | `SkillChance.Green` |
| `skill_chance_grey` | The chance, in percent, a grey recipe raises its skill. | `0` | 0 to 100, clamped | live | `SkillChance.Grey` |
| `skill_chance_mining_steps` | Mining's chance to rise halves each this many points (0: it never does, mangos's default). | `0` | 0 to 300, clamped | live | `SkillChance.MiningSteps` |
| `skill_chance_skinning_steps` | Skinning's chance to rise halves each this many points (0: it never does, mangos's default). | `0` | 0 to 300, clamped | live | `SkillChance.SkinningSteps` |
| `reputation_low_level_kill` | The least rate a grey creature's kill gives reputation at. | `0.2` | 0 to 1, clamped | live | `Rate.Reputation.LowLevel.Kill` |
| `reputation_low_level_quest` | The least rate a quest well below the player gives reputation at: a fifth less for each level past five below, down to this. | `0.2` | 0 to 1, clamped | live | `Rate.Reputation.LowLevel.Quest` |
| `health` | Health players regenerate from spirit. | `1.0` | 0 to 100, clamped | live | `Rate.Health` |
| `mana` | Mana players regenerate from spirit. | `1.0` | 0 to 100, clamped | live | `Rate.Mana` |
| `rage_income` | Rage from blows dealt and taken. | `1.0` | 0 to 100, clamped | live | `Rate.Rage.Income` |
| `rage_loss` | Rage lost out of combat. | `1.0` | 0 to 100, clamped | live | `Rate.Rage.Loss` |
| `energy` | Energy regenerated. | `1.0` | 0 to 100, clamped | live | `Rate.Energy` |
| `damage_fall` | Damage from falls. | `1.0` | 0 to 100, clamped | live | `Rate.Damage.Fall` |
| `auction_time` | How long auctions run (the deposit is the chosen time's). | `1.0` | 0.01 to 100, clamped | live | `Rate.Auction.Time` |
| `auction_deposit` | Auctions' deposits. | `1.0` | 0 to 100, clamped | live | `Rate.Auction.Deposit` |
| `auction_cut` | The auction house's cut of a sale (never more than the sale). | `1.0` | 0 to 100, clamped | live | `Rate.Auction.Cut` |

### `[creatures]`

Creatures: how near they notice players, how far they chase, how they call for help, how long their corpses lie.

| Key | Meaning | Default | Range | Reload | mangos |
|---|---|---|---|---|---|
| `aggro_rate` | Multiplies the distance at which creatures notice players. | `1.0` | 0 to 10, clamped | live | `Rate.Creature.Aggro` |
| `leash_radius` | Yards from where a fight began that a creature chases before it may give up (mangos's default is 30). | `31.0` | 5 to 500, clamped | live | `LeashRadius` |
| `leash_timeout_by_level` | Seconds beyond its leash without a hostile act before a creature goes home, by its level: `level:seconds`, each from that level up (1.12's brackets). | `["1:11", "30:12", "40:13", "45:14", "50:15"]` | any | live |  |
| `leash_check_ms` | How often a fighting creature looks at its leash, from when its fight began: it goes home at the first look past its time, so up to this much past it, never before (0: every update). | `1000` | 0 to 60000, clamped | live |  |
| `leash_standing_ms` | Milliseconds a creature stands still in reach of its victim, attacking, before that renews its leash as a hostile act on it would (and again each as long, while it stands and attacks). | `1250` | 50 to 600000, clamped | live |  |
| `spawn_grace_ms` | Milliseconds a hostile creature just come into the world from its spawn (its first, or a respawn; not a summon) looks for no one to attack, unless attacked: a respawn doesn't catch a player by surprise (0 for none). | `5000` | 0 to 600000, clamped | live |  |
| `unreachable_timeout_secs` | Seconds a creature tries for a victim it can't reach before it goes home. | `24` | 1 to 600, clamped | live |  |
| `evade_out_of_sight` | Whether a creature gives up on a victim the moment it drops out of their sight (their client is told to forget it): it drops them from its fight, and goes home if no one it fights is left in sight, without waiting for its leash. Off, the leash alone decides. | `true` |  | live |  |
| `assistance_radius` | Yards a creature drawn into a fight calls its kind from. | `5.0` | 0 to 100, clamped | live | `CreatureFamilyAssistanceRadius` |
| `assistance_delay_ms` | Milliseconds the called take to come. | `1500` | 0 to 60000, clamped | live | `CreatureFamilyAssistanceDelay` |
| `flee_assistance_radius` | Yards a fleeing creature looks for help within. | `30.0` | 0 to 100, clamped | live | `CreatureFamilyFleeAssistanceRadius` |
| `flee_delay_ms` | Milliseconds a creature flees for help, where its script doesn't say (mangos's default is 10000). | `7000` | 0 to 60000, clamped | live | `CreatureFamilyFleeDelay` |
| `interaction_pause_secs` | Seconds a wandering creature stands still once a player talks to it. | `180` | 0 to 3600, clamped | live | `InteractionPauseTimer` |
| `fan_out_arc_degrees` | Degrees of the arc round their victim that melee attackers from one side fan out over (creatures and players' pets alike): centred on the side they came from, a crowd too big for it standing closer rather than round the back; attackers from clearly separate sides each keep to their own (360 lets them go all round). | `120.0` | 30 to 360, clamped | live |  |
| `corpse_decay_normal` | Seconds a normal creature's corpse lies (no longer than its respawn). | `300` | 1 to 86400, clamped | live | `Corpse.Decay.NORMAL` |
| `corpse_decay_rare` | Seconds a rare's corpse lies. | `900` | 1 to 86400, clamped | live | `Corpse.Decay.RARE` |
| `corpse_decay_elite` | Seconds an elite's corpse lies. | `600` | 1 to 86400, clamped | live | `Corpse.Decay.ELITE` |
| `corpse_decay_rare_elite` | Seconds a rare elite's corpse lies. | `1200` | 1 to 86400, clamped | live | `Corpse.Decay.RAREELITE` |
| `corpse_decay_world_boss` | Seconds a boss's corpse lies. | `3600` | 1 to 86400, clamped | live | `Corpse.Decay.WORLDBOSS` |

### `[guards]`

Town guards, as mangos-classic calls them: a guard each time a creature that calls the guards takes a victim. A town's alarm counts the guards called there lately and cools when the calls stop; as it rises, the guards grow harder to fight, a capital sends its elite two at a time, then its Elite Guards, and at the top its champion comes with more of them: Jaina Proudmoore to Stormwind, Ironforge and Darnassus, Rexxar to Orgrimmar, the Undercity and Thunder Bluff.

| Key | Meaning | Default | Range | Reload | mangos |
|---|---|---|---|---|---|
| `despawn_secs` | Seconds a called guard stays once out of combat (mangos-classic's 30); it goes at once when it dies. | `300` | 5 to 86400, clamped | live |  |
| `wander_yards` | Yards a called guard wanders about where it came, out of combat, and again once home from a fight. | `10.0` | 0 to 30, clamped | live |  |
| `alarm_half_life_secs` | Seconds without a call after which a town's alarm halves. | `300` | 10 to 86400, clamped | live |  |
| `avoidance_from` | Guards in the alarm from which each new guard comes with Avoidance (spell 23198's aura: area spells miss it that many percent more often). | `20` | 1 to 100000, clamped | live |  |
| `avoidance_step_pct` | Avoidance, in percent, at the threshold and for each further `avoidance_step_guards` guards. | `5` | 0 to 100, clamped | live |  |
| `avoidance_step_guards` | Guards in the alarm per step of Avoidance. | `10` | 1 to 100000, clamped | live |  |
| `avoidance_max_pct` | The most Avoidance a guard comes with, in percent. | `50` | 0 to 100, clamped | live |  |
| `royal_from` | Guards in the alarm from which a call brings two of the town's elite (Stormwind's Royal Guard, Orgrimmar's Kor'kron, Undercity's Royal Dreadguard, Thunder Bluff's Honor Guard), or two of its guards where it has none. | `40` | 1 to 100000, clamped | live |  |
| `elite_from` | Guards in the alarm of a defended city (one in `jaina_cities` or `rexxar_cities`) whose crossing brings `elite_count` of the city's Elite Guards (Stormwind's, Ironforge's, Darnassus's Sentinels, Orgrimmar's Grunts, the Undercity's Deathguards, Thunder Bluff's Bluffwatchers) near the call that crossed it, against its attacker: once each time the alarm rises through it, not at each call. | `50` | 1 to 100000, clamped | live |  |
| `elite_count` | Elite Guards the crossing of `elite_from` brings. | `2` | 0 to 20, clamped | live |  |
| `jaina_cities` | The cities Jaina defends, by area: 1519 Stormwind City, 1537 Ironforge, 1657 Darnassus. Their alarms bring their Elite Guards and her; empty, she never leaves Theramore. She is one: called by one while she is out, a city waits, and its next call after she is home brings her. | `[1519, 1537, 1657]` |  | live |  |
| `jaina_from` | Guards in the alarm of one of Jaina's cities from which she comes, if she is alive and at home in Theramore. | `60` | 1 to 100000, clamped | live |  |
| `jaina_stays_secs` | Seconds Jaina stays once she has no one left to fight and is out of combat, before she goes home. | `60` | 5 to 86400, clamped | live |  |
| `jaina_elites` | The city's Elite Guards who come with Jaina, around her, walk to her side fighting what they meet, guard her, and leave with her. | `4` | 0 to 20, clamped | live |  |
| `jaina_elites_yards` | Yards from Jaina her Elite Guards come. | `40.0` | 5 to 100, clamped | live |  |
| `jaina_respawn_secs` | Seconds Jaina takes to come back to Theramore once she has died in a city (her spawn's own time, a day). | `86400` | 5 to 2592000, clamped | live |  |
| `rexxar_cities` | The cities Rexxar defends, by area: 1637 Orgrimmar, 1497 the Undercity, 1638 Thunder Bluff. Their alarms bring their Elite Guards and him, with Misha; empty, he never leaves Desolace. One Rexxar, as one Jaina. | `[1637, 1497, 1638]` |  | live |  |
| `rexxar_from` | Guards in the alarm of one of Rexxar's cities from which he comes, if he is alive and at home in Desolace. | `60` | 1 to 100000, clamped | live |  |
| `rexxar_stays_secs` | Seconds Rexxar stays once he has no one left to fight and is out of combat, before he goes. | `60` | 5 to 86400, clamped | live |  |
| `rexxar_elites` | The city's Elite Guards who run in with Rexxar, behind him, guard him, and run off with him. | `4` | 0 to 20, clamped | live |  |
| `rexxar_arrive_yards` | Yards from the fight Rexxar comes into the city, out of sight (past the 100 yards a player sees and its 10 more), to run in; nearer where no walk from there reaches the fight. | `110.0` | 10 to 300, clamped | live |  |
| `rexxar_run_yards` | Yards Rexxar runs off before he is gone, as he leaves a city and as he leaves Desolace for one. | `40.0` | 5 to 100, clamped | live |  |
| `rexxar_run_speed` | Rexxar's run speed as he comes and goes, as a multiple of his own (his template's, 8 yards a second). | `2.0` | 1 to 5, clamped | live |  |
| `rexxar_respawn_secs` | Seconds Rexxar takes to come back to Desolace once he has died in a city (a day, as Jaina's). | `86400` | 5 to 2592000, clamped | live |  |

The capitals, their Elite Guards and their champions' teleport places are data in `src/game/cities.rs`: an area in `jaina_cities` that isn't one of her three, or in `rexxar_cities` one of his, is ignored. `jaina_city` (one area, Stormwind's) was replaced by `jaina_cities`: a config that still sets it is refused as an unknown key.

### `[players]`

New characters, the level cap, the realm's type, and what is left of the dead.

| Key | Meaning | Default | Range | Reload | mangos |
|---|---|---|---|---|---|
| `start_level` | The level new characters start at (no higher than `max_level`). | `1` | 1 to 60, clamped | live | `StartPlayerLevel` |
| `max_level` | The highest level a player can reach. | `60` | 1 to 60, clamped | restart | `MaxPlayerLevel` |
| `start_money` | Copper new characters start with. | `0` | 0 to 2147483647, clamped | live | `StartPlayerMoney` |
| `characters_per_realm` | Characters an account may have on the realm. | `10` | 1 to 10, clamped | live | `CharactersPerRealm` |
| `pvp_realm` | A PvP realm: an account's characters are all of one side, and everyone is flagged for PvP. | `false` |  | restart | `GameType` |
| `always_max_skill_for_level` | Weapon skills and Defense at their caps, at login and each level, rather than raised by use from 1. | `false` |  | live | `AlwaysMaxSkillForLevel` |
| `bones_hours` | Hours the bones a corpse turns to lie where it was, once its player rises (reclaims it, is raised, or a spirit healer raises them), seen by everyone; 0 leaves none. Bones in the open world are kept across a restart, with the time they had left; a dungeon's or a battleground's go with its copy. mangos-classic has no time for them: its bones lie until their grid unloads, aren't saved, and `Death.Bones.World` and `Death.Bones.Battleground` turn them off. | `18` | 0 to 8760, clamped | live |  |
| `group_reward_yards` | Yards from a kill a group's member must be for a share of it: its XP, loot, quest credit, reputation and honor (in a battleground, its honorable kill). | `74.0` | 5 to 500, clamped | live | `MaxGroupXPDistance` |
| `death_sickness_level` | The level from which a spirit healer's resurrection brings sickness: a minute at this level, a minute more a level, ten at most. Above the level cap, never. | `11` | 1 to 100, clamped | live | `Death.SicknessLevel` |
| `max_primary_trade_skill` | Primary professions (alchemy, mining, tailoring, ...) a player may learn. | `2` | 0 to 10, clamped | live | `MaxPrimaryTradeSkill` |
| `durability_loss_chance_damage` | The chance, in percent, a blow dealt or taken wears a point off a random piece of a player's gear. | `0.5` | 0 to 100, clamped | live | `DurabilityLossChance.Damage` |
| `group_offline_leader_secs` | Seconds a group's leader may be offline before the lead goes to a member online (a raid's assistant first); with no one online, it waits. | `300` | 0 to 86400, clamped | live | `Group.OfflineLeaderDelay` |

### `[groups]`

Groups kept across restarts.

| Key | Meaning | Default | Range | Reload | mangos |
|---|---|---|---|---|---|
| `expire_offline_hours` | Hours a group may go with no member online before it is deleted, in memory and in the store; a member logging in before then keeps it. | `24` | 1 to 87600, clamped | live |  |
| `member_stats_spread` | Each grouped player's stats go to the members who can't see them once a second (`SMSG_PARTY_MEMBER_STATS`), each player's at a moment of the second of their own, spread over the second's updates, as each player's own update in mangos sends theirs. Off, every player's at once, once a second: a battle of 1,600 grouped put 7 ms into that update. | `true` |  | live |  |

### `[environment]`

Water and lava: how long a player has before they come to harm, and lava's burn.

| Key | Meaning | Default | Range | Reload | mangos |
|---|---|---|---|---|---|
| `breath_secs` | Seconds of breath under water before drowning. | `60` | 1 to 3600, clamped | live | `MirrorTimer.Breath.Max` |
| `fatigue_secs` | Seconds in the deep sea before fatigue. | `60` | 1 to 3600, clamped | live | `MirrorTimer.Fatigue.Max` |
| `lava_secs` | Seconds touching lava before it burns. | `1` | 0 to 60, clamped | live | `MirrorTimer.Environmental.Max` |
| `lava_damage_min` | The least fire damage lava does every two seconds. | `605` | 0 to 1000000, clamped | live | `EnvironmentalDamage.Min` |
| `lava_damage_max` | The most (no less than `lava_damage_min`). | `610` | 0 to 1000000, clamped | live | `EnvironmentalDamage.Max` |

### `[quests]`

Quests: which givers show what.

| Key | Meaning | Default | Range | Reload | mangos |
|---|---|---|---|---|---|
| `high_level_hide_diff` | Levels a player may be short of a quest's least level and still see its giver's grey "!"; further below, the giver shows nothing for it. -1 shows it at any gap. | `7` | -1 to 60, clamped | live | `Quests.HighLevelHideDiff` |

### `[spells]`

Spells: how far past its radius an area about its caster or at a place (Arcane Explosion, Frost Nova, Blizzard) or a cone (Cone of Cold, a dragon's breath) reaches a unit when one of the two is moving. A player's area reaches a creature's size (its combat reach) past the radius besides, as mangos-classic's does.

| Key | Meaning | Default | Range | Reload | mangos |
|---|---|---|---|---|---|
| `area_leeway_moving_yards` | Yards an area or a cone reaches past its radius when its caster or the unit runs (forward or back, not walking): mangos-classic's `AOE_LEEWAY`, which it gives for the caster's running alone. | `2.0` | 0 to 10, clamped | live |  |
| `area_leeway_strafing_yards` | Yards it reaches when either strafes (no less than `area_leeway_moving_yards`): mangos-classic's `MELEE_LEEWAY`, its reach for two units running. | `2.6666667` | 0 to 10, clamped | live |  |

The leeway goes beyond mangos-classic, which gives its 2 yards for the caster's running alone: here the unit's
running counts as well, and a strafe (either side's) gets the larger leeway. Both at 0 is mangos-classic's area
without its leeway; the creature's size is always counted, as mangos-classic counts it (a player's area, a creature
in it), and never for a player in a player's area or for a creature's area.

### `[instances]`

Dungeon and raid copies.

| Key | Meaning | Default | Range | Reload | mangos |
|---|---|---|---|---|---|
| `unload_delay_secs` | Seconds an empty copy stays up. What it remembers (its dead, who went in) is kept at least thirty minutes after its last use, for its players to come back to. | `1800` | 1 to 86400, clamped | live | `Instance.UnloadDelay` |
| `reset_hour` | The hour of the day, UTC, raids reset at, on their reset days. | `4` | 0 to 23, clamped | live | `Instance.ResetTimeHour` |
| `entries_per_hour` | Copies an account may go into an hour; one it was in within the hour doesn't count again. | `5` | 1 to 1000, clamped | live |  |

### `[battleground]`

Battlegrounds' queues and matches.

| Key | Meaning | Default | Range | Reload | mangos |
|---|---|---|---|---|---|
| `start_delay_secs` | Seconds from a match's first arrival to its start. | `120` | 0 to 600, clamped | live |  |
| `min_players` | Players a side needs for a match; 0 for each battleground's own. | `0` | 0 to 40, clamped | live |  |
| `auto_leave_secs` | Seconds after a match ends before everyone is sent home. | `120` | 10 to 600, clamped | live |  |
| `invitation_secs` | Seconds an invitation to a match stands. | `120` | 10 to 600, clamped | live |  |
| `cast_deserter` | A player who leaves a match before its end is a Deserter, kept out of battlegrounds for a while. | `true` |  | live | `Battleground.CastDeserter` |
| `premature_finish_secs` | Seconds a match goes on with a side short of players before it ends, the side ahead (or the larger) winning; 0 never ends it. | `300` | 0 to 3600, clamped | live | `BattleGround.PrematureFinishTimer` |

### `[outdoor_pvp]`

World PvP on the continents.

| Key | Meaning | Default | Range | Reload | mangos |
|---|---|---|---|---|---|
| `eastern_plaguelands` | The Eastern Plaguelands' four towers, their buffs (there and in Stratholme and Scholomance) and the Crown Guard graveyard. | `true` |  | restart | `OutdoorPvp.EPEnabled` |
| `silithus` | Silithus's silithyst and the Cenarion Favor (there and in Ahn'Qiraj). | `true` |  | restart | `OutdoorPvp.SIEnabled` |

### `[events]`

World events the server runs of itself.

| Key | Meaning | Default | Range | Reload | mangos |
|---|---|---|---|---|---|
| `elemental_invasion` | The Elemental Invasion: rifts in Un'Goro, Silithus, Azshara and Winterspring, their stages and lords, then days of rest. Off, it stops where it is. | `true` |  | live |  |
| `scourge_invasion` | The Scourge Invasion's necropolises over the zones it attacks, as `.invasion on` (Thistle Tea's `scourge_invasion`, off). A GM's `.invasion on` or `off` holds until this changes. | `false` |  | live |  |
| `booty_run_first_hour` | The hour of the day, on the server's clock, of Gurubashi Arena's first Booty Run (vmangos's event 16): Short John Mithril leaves his chest on the pit's floor then and every `booty_run_every_minutes` after, for the event's two hours. vmangos's row has 23:00, midnight on its UTC+1 server. | `0` | 0 to 23, clamped | live |  |
| `booty_run_every_minutes` | Minutes from one Booty Run's start to the next, counted from `booty_run_first_hour` each day. | `180` | 1 to 1440, clamped | live |  |

### `[anticheat]`

The movement check: a player who moves faster than they can, over time, is pulled back. GMs are never checked.

| Key | Meaning | Default | Range | Reload | mangos |
|---|---|---|---|---|---|
| `speed_check` | Check players' movement at all. | `true` |  | live |  |
| `speed_tolerance` | How much faster than their speed a player may seem to go. | `1.25` | 1 to 10, clamped | live |  |
| `latency_allowance_secs` | Seconds of their speed a player may get ahead by: the lag their packets may bunch up by. Time earns it back; however many packets they send, they go no further. | `2.0` | 0 to 5, clamped | live |  |
| `distance_allowance_yards` | Yards a player may get ahead by besides, once, not per packet; and how far a client under a root may say it is before it is put back. | `3.0` | 0 to 100, clamped | live |  |

### `[accounts]`

Who may log in, and who is a GM.

| Key | Meaning | Default | Range | Reload | mangos |
|---|---|---|---|---|---|
| `everyone_gm` | Every account is an administrator. For development and load tests only. | `false` |  | restart |  |
| `creation` | `auto`: an unknown name gets an account at its first login, with the name as its password (development and load tests). `existing`: only accounts made with `.account create`. | `"auto"` |  | restart |  |
| `gm` | GM levels by account: 1 moderator, 2 game master, 3 administrator, as `{ ADMIN = 3 }`. | `{}` |  | restart |  |

### `[gm]`

GM commands and GMs' characters.

| Key | Meaning | Default | Range | Reload | mangos |
|---|---|---|---|---|---|
| `start_level` | The level a GM's new characters start at, if above `[players] start_level`. | `1` | 1 to 60, clamped | live | `GM.StartLevel` |
| `command_levels` | The GM level a command needs, by its name, over the server's own (0 player to 3 administrator), as `{ kick = 2, announce = 2 }`. | `{}` |  | live |  |
| `player_commands` | Players' commands: `.help`, `.commands`, `.save`, `.start`, `.dismount`, `.server info\|motd`, `.gm ingame`, `.account` and `.account password <old> <new> <new>`. Off, a player's "." line is chat. | `true` |  | live | `PlayerCommands` |

### `[spawn]`

Where new characters start, instead of their race's starting zone: peon's heartbeat placement assumes Gurubashi Arena's pit.

| Key | Meaning | Default | Range | Reload | mangos |
|---|---|---|---|---|---|
| `enabled` | Start new characters here. | `false` |  | restart |  |
| `map` | The map (0 Eastern Kingdoms, 1 Kalimdor). | `0` |  | restart |  |
| `x` | Where on the map, in yards. | `0.0` |  | restart |  |
| `y` | Where on the map, in yards. | `0.0` |  | restart |  |
| `z` | Where on the map, in yards. | `0.0` |  | restart |  |
| `orientation` | Facing, in radians. | `0.0` |  | restart |  |

### `[arena]`

Gurubashi Arena's last man standing: `.arena start [countdown s] [max minutes]` starts one with everyone alive on the pit's floor.

| Key | Meaning | Default | Range | Reload | mangos |
|---|---|---|---|---|---|
| `every_minutes` | Minutes between scheduled battles; 0 for only those a GM starts. | `0` | 0 to 10080, clamped | live |  |
| `countdown_secs` | Seconds of countdown before a battle. | `30` | 0 to 3600, clamped | live |  |
| `ring_after_secs` | Seconds into the fight the ring of fire starts closing. | `120` | 0 to 3600, clamped | live |  |
| `ring_every_secs` | Seconds between the ring's steps. | `20` | 1 to 3600, clamped | live |  |
| `ring_step_yards` | Yards the ring closes by at each step. | `5.0` |  | live |  |
| `ring_min_yards` | The ring's smallest radius. | `6.0` |  | live |  |
| `max_minutes` | The longest a battle runs: then the ring is at its smallest and burns its hardest. | `20` | 0 to 10080, clamped | live |  |
| `reward_copper` | The champion's prize in copper. | `250000` |  | live |  |
| `reward_item` | The champion's item (Arena Grand Master). | `19024` |  | live |  |
| `champion_spell` | The champion's buff (Spirit of Zandalar). | `24425` |  | live |  |
| `min_fighters` | Fighters a battle needs to start. | `2` |  | live |  |
| `off_floor_secs` | Seconds a fighter may stand off the pit's floor before they have fled. | `5` | 0 to 600, clamped | live |  |
| `lie_secs` | Seconds the fallen lie before their ghosts go up to the stands. | `5` | 0 to 600, clamped | live |  |
| `multi_kill_secs` | Seconds within which a fighter's kills are a double, triple or more. | `10` | 0 to 600, clamped | live |  |
| `roll_call_secs` | Seconds between the announcer's counts of the fighters left, when no one falls. | `60` | 5 to 3600, clamped | live |  |
| `ffa_grace_secs` | Seconds a player keeps the free-for-all flag after walking out of an arena's area (Gurubashi's pit), so the edge can't be teased; back in within them, it carries on. A death or a teleport ends them. 0 drops the flag at once, as mangos does. | `20` | 0 to 3600, clamped | live |  |

### `[hyperspawn]`

Hyperspawn: in the races' starting areas, the faster creatures die in a pocket (a square of the map, `pocket_yards` across), the faster they come back. Each pocket keeps its kills a minute, decaying over `window_secs`, per spawn it has; a death's respawn is its normal one (`[rates] respawn_time` applied) divided by a factor that is 1 at or under `quiet_rate` and rises by `gain` for each kill a minute per spawn over it, to `max_factor`, never under `floor_secs`. A kill that heats a pocket brings its waiting dead's respawns forward too. The factor is capped by the crowd: the living players about the pocket (it and the eight around it) per spawn there. At or under `crowd_quiet` a respawn is its normal one however fast they kill (the kill rate alone fed on its own hastened respawns: a few players at a camp kept it at the floor); over it, the cap rises by `crowd_gain` for each player a spawn over. Rares, elites, bosses, named creatures (a template with one spawn on its map, or one its pool keeps one of up), quest givers, scripted creatures and summons are left as they are, but for a named creature with a crowd waiting on it: `named_crowd` living players within `named_yards` of its home bring it back `named_secs` after its death, whether they stood there when it died or gathered while it waited (the map looks once a second at its named dead). Its corpse stays, with its loot, and the new one comes beside it. A named creature the navmesh puts outside the areas it stands in is taken by `named_also`. A GM's `.hyperspawn` shows the pocket they stand in and the named creature nearest them. Decision 77 in [DECISIONS.md](DECISIONS.md) has the design and a worked example.

Past the starting areas it is off unless a run turns it on: `zones` takes whole zones (a spawn by its zone as by its area), and `named_ranks` the named elites and rares; both are empty by default. A pocket's spawns are what stands there at once: a pooled spawn counts the share of the time its pool keeps it up (a pool of fifty chests that keeps nine up is nine chests to the crowd about them). A creature a pool keeps one of up, at one of several places, is a named creature: the players by any of the pool's places are its crowd, and the pool picks where it comes back. A run of forty bots through the zones of levels 6 to 22 sets `zones`, a lower `crowd_quiet` and `named_crowd`, and a `max_factor` that keeps a camp of casters from re-forming on its looters (decision 77, "Past the starting areas", has the block and why).

| Key | Meaning | Default | Range | Reload | mangos |
|---|---|---|---|---|---|
| `enabled` | Hyperspawn on. | `true` |  | live |  |
| `areas` | The areas it is on in (`AreaTable.dbc`, as the navmesh gives a point's): 9 Northshire Valley, 34 Echo Ridge Mine and 59 Northshire Vineyards; 132 Coldridge Valley; 188 Shadowglen, 256 Aldrassil and 257 Shadowthread Cave; 363 the Valley of Trials and 365 Burning Blade Coven; 220 Red Cloud Mesa, 221 Camp Narache and 358 Brambleblade Ravine; 154 Deathknell and 155 Night Web's Hollow. | `[9, 34, 59, 132, 188, 256, 257, 363, 365, 220, 221, 358, 154, 155]` |  | live |  |
| `zones` | The zones it is on in whole (`AreaTable.dbc`'s zones, as the navmesh gives a point's): a spawn is taken by its zone as well as by `areas`, the zone's own ground, its subzones and its caves' ends alike (12 is all of Elwynn Forest, 17 the Barrens). None by default: hyperspawn is the starting areas' unless a load test's run lists the zones its bots quest in. | `[]` |  | live |  |
| `floor_secs` | The shortest respawn it gives, in seconds (the global 5 s floor is not its). | `2.0` | 0 to 3600, clamped | live |  |
| `max_factor` | The most a respawn is divided by. | `150.0` | 1 to 100000, clamped | live |  |
| `window_secs` | Seconds over which a pocket's kills decay (the exponential's time constant: a kill counts e times less after it). | `82` | 1 to 86400, clamped | live |  |
| `quiet_rate` | Kills a minute per spawn of the pocket at or under which a respawn is its normal one. | `0.3` | 0 to 1000, clamped | live |  |
| `gain` | What the factor rises by for each kill a minute per spawn over `quiet_rate`. | `80.0` | 0 to 100000, clamped | live |  |
| `crowd_quiet` | Living players about a pocket (it and the eight around it) a spawn of theirs at or under which a respawn is its normal one, however fast they kill. | `1.0` | 0 to 1000, clamped | live |  |
| `crowd_gain` | The most the factor may be for each player a spawn about the pocket over `crowd_quiet` (the kill rate's factor capped by it). | `20.0` | 0 to 100000, clamped | live |  |
| `pocket_yards` | The side of a pocket, in yards (the map's grid cell is 50). | `50.0` | 5 to 533, clamped | live |  |
| `objects` | Quest objects (the chests and plants a quest has gathered, and those a quest has used) come back faster too, by the rate they are used at in their pocket, on the same curve. | `true` |  | live |  |
| `loot_wait_secs` | The longest, in seconds, a hastened creature's corpse with loot left on it (or a skin) holds its respawn back: one looted clean comes back at its time, one no one loots after this. | `30` | 0 to 3600, clamped | live |  |
| `named_crowd` | Living players within `named_yards` of a named creature's home at which it comes back `named_secs` after its death, not at its normal time: there when it dies, or gathered while it waits. One its pool keeps one of up (Lakota'mani's four places) has each of the pool's places for a home: a player by any counts, and the pool picks where it comes back. Rank (but for `named_ranks`), quest givers, scripts and summons exempt it as they do the rest. 0 turns this off. | `6` | 0 to 10000, clamped | live |  |
| `named_secs` | Seconds from a named creature's death to its respawn with such a crowd about (never longer than its normal respawn). Its corpse stays with its loot as a hastened creature's does, the new one beside it. | `15.0` | 0 to 3600, clamped | live |  |
| `named_yards` | How far from a named creature's home, in yards, a living player counts in its crowd. | `50.0` | 1 to 533, clamped | live |  |
| `named_also` | Named creatures, by template, the named rule takes though the navmesh puts their spawn outside `areas`: 3183 Yarrog Baneshadow stands in the deep end of the Burning Blade Coven, which the navmesh gives Durotar's own id. Only a named creature is taken. | `[3183]` |  | live |  |
| `named_ranks` | The ranks (`creature_template.rank`: 1 elite, 2 rare elite, 3 boss, 4 rare) whose named creatures the named rule takes as it does a normal one: `[1]` brings Vagash or Hogger back `named_secs` after their death for a crowd. None by default: elites and rares keep their own time (a rare back in 15 s is a source of loot). The kill rate takes no rank but normal whatever is listed. | `[]` |  | live |  |

### `[record]`

The fight record ([TESTING.md](TESTING.md#the-fight-record)): a map copy's every unit's place and state, sampled, and each move, cast, aura, blow, heal, death, threat, victim and notice as it happens, a line of JSON each, in a file per copy. Off unless a map is named here, or a GM says `.record on` in it (`.record mark <text>` marks it, `.record off` ends it). Its writing is off the map's thread. Decision 105 in [DECISIONS.md](DECISIONS.md).

| Key | Meaning | Default | Range | Reload | mangos |
|---|---|---|---|---|---|
| `maps` | The maps recorded from their start, by id (each copy of one, a file each): `[30]` is Alterac Valley. A copy started after a reload takes the new list; one running is left as it is. | `[]` |  | live |  |
| `every_ms` | Milliseconds between the samples of every unit's place and state (a unit's line only once it changed, or a second on). | `100` | 20 to 60000, clamped | live |  |
| `dir` | Where the records go: `map<id>-<copy>-<time>.jsonl`, or the name `.record on <name>` gives. A Windows path as `[world] data_dir`'s: in single quotes, or with forward slashes. | `"record"` |  | live |  |
| `refusals` | A file for what the server refuses a player without a word, a line of JSON each with why: a hello, a quest taken or turned in, a vendor's or a trainer's list asked of an NPC the player may not deal with now (out of reach and by how much, dead, fighting, hostile), a quest object used out of reach. The client is told nothing; a load test's triage reads this (`peon run triage`). None, with no name. Nothing to do with the fight record's maps: every map's, from the server's start. Decision 124 in [DECISIONS.md](DECISIONS.md). | `""` |  | restart |  |


## What is configurable, and what is not

These tunables were constants and are now keys, at the same defaults:

- **Rates (`[rates]`):** XP from kills, quests and exploration; drop chances by quality, of references and of quest
  items; money from creatures, chests and items; honor; reputation gains, and the least a grey kill or an old quest
  gives; rested XP in game and offline; creatures' respawn times; skill-up sizes for crafting, gathering, weapons and
  defense; recipes' skill-up chances by colour; players' health, mana and energy regeneration, rage's gain and loss;
  fall damage; auctions' times, deposits and cuts.
- **World (`[world]`):** the honorable kills a week's ranking needs, the `/who` list's length, the weather and how
  often it changes, the least auction deposit, the realm's name.
- **Visibility (`[visibility]`):** the continents', dungeons', battlegrounds' and flights' distances.
- **Chat (`[chat]`):** how far a say, a yell and an emote carry, players' and creatures'; the flood control's lines,
  gap and mute.
- **Creatures (`[creatures]`):** the aggro range factor, the leash radius, the leash and unreachable timeouts, the
  call-for-help radius and delay, the fleeing creature's search radius and time, a talked-to creature's pause, the
  fan-out's arc, and the corpse decay by rank.
- **Players (`[players]`):** the start level and money, the level cap, the characters per account, the PvP realm,
  the group reward range (XP, loot, quest credit, reputation, honor), resurrection sickness's first level, the
  primary professions, gear's wear from blows.
- **Groups (`[groups]`):** how long a group with no member online is kept.
- **Environment (`[environment]`):** the breath, fatigue and lava timers, and lava's damage.
- **Spells (`[spells]`):** how far past its radius an area or a cone reaches a running or strafing unit, or a running or
  strafing caster's.
- **Instances (`[instances]`):** an empty copy's unload time, the raids' reset hour, the copies an account enters an
  hour.
- **Battlegrounds (`[battleground]`):** the start delay, the minimum players, the auto-leave and invitation times, the
  Deserter.
- **World PvP and events (`[outdoor_pvp]`, `[events]`):** the Eastern Plaguelands' and Silithus's world PvP, the
  Elemental and Scourge Invasions.
- **Anticheat (`[anticheat]`):** the speed check, its tolerance, its lag and distance allowances.
- **The arena (`[arena]`):** its fled, lying, multi-kill and roll-call times.
- **GM (`[gm]`):** a GM's start level, and each command's GM level.

The realm list shows the realm as PvP when `[players] pvp_realm` is on (it showed every realm as normal).

These stay constants, because they are the client's or 1.12's rules, the game's formulas, or the engine's own
tuning:

- **The client's and 1.12's rules:** packet layouts and opcodes; the XP formula, its grey levels and group bonuses;
  the honor brackets and weekly earnings; rest's accrual rate and pool cap (the rates scale them); the 6-second
  combat and 5-minute PvP timeouts; the five-second rule, the 2-second regeneration tick and its formulas (the rates
  scale them); the
  corpse reclaim delays and range; the logout's 20 seconds (the client counts them down itself); a loot roll's
  minute; the 60 seconds before one who doesn't belong in a copy is sent out; mail's 30 days (3 once read, or with
  cash on delivery); the auction houses' deposit and cut percentages (the rates scale them); the friend and ignore
  lists' 50 and 25; party and raid sizes; battlegrounds' 30-second resurrection waves, their buffs' and flags'
  timers; spell rules and the combat table; the scripted events' own numbers (the Elemental Invasion's stages and
  rests, the Scourge's attack windows, the ghost magnets, Omen).
- **The engine's tuning:** the aggro scan's half second, the leash sweep's ten, the call-for-help pulse, visibility's
  margin and move threshold (see [PERFORMANCE.md](PERFORMANCE.md)), the 5-second sweep of mail, auctions and
  instances, the shutdown's wait, and the 5-second floor on a respawn (outside hyperspawn's areas, where
  `[hyperspawn] floor_secs` is the floor).
- **Pets:** their leash and level cap follow their master's.
- **The listeners:** the login server's port 3724 and the world's 8085, on all interfaces. Making them keys is a
  change to who can reach the server, so it is left for its own decision.

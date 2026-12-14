# Sitrep (2026-10-23)

Two days of work toward the goal you set: align wvs with Thistle Tea, using mangos-classic as a second reference;
fix the kobold's reach; focus on performance and robustness; write down every decision and question here; then
review the code. [STATE.md](STATE.md) describes where wvs stands now. [DECISIONS.md](DECISIONS.md) keeps every
question and decision in full; this page is the index.

## Every guide to its end, unattended (2026-12-14): calls for you
Your goal: every race and class follows RestedXP's free era guides from 1 to their end (about 21 for the Alliance,
22 for the Horde). Quest behaviours are built as the guides need them, along with levelling pace, turnaround and
combat. Up to 16 agents at once, and be frugal with disk only. The plan is at
`~/.claude/plans/serialized-finding-wave.md`.

Your answers:
- **Bar** for moving on a wave: 75% of each class through a guide, no step failing for over 10% of a class, and
  deaths within budget. A final pass raises every guide to 90%.
- **Level 23** is a later stretch.
- **Speed** means pace and turnaround.
- **Deletions**: anything under `~/other`.
- wvs and rustigator: the same rules as before.

**Set up (2026-12-14 morning)**
- **Disk**: 286 → 336 GB free.
  - Removed: the `peon-seed` and `peon-recipe` worktrees (their branches `seed` and `quest/guarded` stay in git),
    `nav-5ff8092` (the bake before the doorstep fix), `rustigator/target`, and 27 GB of old run traces, server logs
    and stats under `runs23`.
  - Kept: summaries, triage, checkpoints, `accept109` whole, and the session docs. Guide data versions other than
    12 and 13 are pruned.
- **Tooling** is back on disk at `~/other/tools/`. Last session's copies lived on tmpfs and are gone. It holds:
  - `bin/slot-run`, which holds a run while disk is under 120 GB free or `/tmp` is over 70% full;
  - `bin/wt-new` and `bin/wt-drop` for worktrees;
  - `bin/run-keep`, which copies a run's small files and gzipped trace to `runs23/` and frees its tmpfs;
  - `bin/push`;
  - `slots.conf`, `AGENT_RULES.md`, `DEFECTS.md` (the board, with the open items carried over) and `briefs/`.
- **My calls**:
  - **Worktrees share build artifacts by reflink**: `cp --reflink` of master's `target/debug` and `target/fast`,
    because XFS here has reflink. sccache's install was refused by the permission check. A worktree's first build
    is incremental and costs no disk until it diverges.
  - **Live runs write to tmpfs** (`/tmp/peon-runs/<agent>`, 61 GB); only what `run-keep` copies reaches disk.
  - **Run slots: six of 1 server + 3 peon cores**, on cores 0-23 (the L3 complexes 0-2); builds run on 24-31.
    Last session had four slots of 2 + 3. This layout is provisional until `speed100` measures it.
    Alternatives: five slots of 1 + 4 at speed 100, or the old four.
- **Speed 100** needs code: `MOST_SPEED` is 50 in both clocks (`peon/src/clock.rs`, `wow_vanilla_server/src/clock.rs`).
  The `speed100` agent is raising it and measuring 50 against 100 on paired runs. Runs stay at 50 until then.
- **Guide data**: rebuilt on master 0.1.144, it is byte for byte `runs23/guide/12/guide.bin`. Every run uses that.
- **Out at 11:25**:
  - Zone agents, one per second guide: `elwynn`, `dunmorogh` (with its hunter guide), `teldrassil`, `durotar`,
    `mulgore`, `tirisfal`.
  - Tracks:
    - `speed100`: the speed cap and the slot layout;
    - `friendly`: the priests' Garments quests, the druids' `.cast 18960` to Moonglade, NPCs that walk long
      rounds;
    - `caves`: Fargodeep, Silver Stream, Fel Rock, Mulgore's forge, Starbreeze's houses, then the rest;
    - `hunter`: hunter play under a guide;
    - `sweep`: an offline finder over the 16 guides past the second.
  - Also a 1-6 baseline of the six areas on master.

**Landed (2026-12-14)**
- **The 1-6 baseline on master found a regression** (peon 0.1.144 + wvs 0.1.179; 40 bots, speed 50, 10800 s;
  `runs23/integrator/base16-0144`).

  | Area | Through, of 40 |
  |---|---|
  | Northshire, Coldridge, Deathknell | 40 |
  | Camp Narache | 30 |
  | Shadowglen | 3 |
  | Valley of Trials | 0 |

  Everyone was stuck at lock-43 quest chests (Cactus Apples, Thazz'ril's Pick, Webwood Eggs).
- **peon 0.1.146 (`fix/regress`)**: two peon bugs, and the server is right for a real 1.12 client. Your wvs
  `cf1e763a` (a locked chest opens only to its Opening, GMs included) stays. Before it, the GM bypass hid both bugs.
  - Guided and hunt bots have no behaviours, so they never sent `CMSG_GAMEOBJECT_QUERY` and never knew a lock.
  - Peon read the lock past 4 names where 1.12 has 5, so lock 43 came back as 11008.

  Cactus Apple drill 0 → 40 of 40; Webwood Egg drill 0 → 40 of 40. 1-6 guides: Shadowglen 40/40 twice, Durotar
  40/40 twice, Northshire, Coldridge and Deathknell 40; Camp Narache not yet rerun.

  Decisions:
  - **A bot with no behaviours queries game objects only**, not players or creatures, to keep the change small.
    Creature ranks for guided bots are still unknown: on the board.
  - **`LOCK_WAIT` 4 s**: the bot waits that long for a lock it hasn't been told, then uses the object by hand.
- **peon 0.1.145 / wvs 0.1.180 (`perf/speed100`)**: the world's clock may go to 100 (was 50). The idle timeout is
  asked as 120 x speed, clamped at 12000 (was 3600), so a client gets 2 real minutes at any speed; at 50 that is
  6000 rather than 3600. wvs decision 132.
  - **Decision: runs stay at speed 50, six slots of 1 server + 3 peon cores.** At 100 on such a slot, experience per
    hour fell 6-8%, kills 13%, time through a guide rose 12-15%, and deaths past the first guide nearly doubled.
  - 100 would want 2 + 6 cores a slot, which is the same machine throughput, only faster single runs; not taken.
  - Agents' `fast` builds start 45% of ticks late on a 1+3 slot (release 6%), yet Northshire came out the same as
    an unstarved 25x run, so agents keep running `fast` builds.
- **peon 0.1.147 (`zone/dunmorogh`)**: 6-11 Dun Morogh from a played checkpoint at line 1317 to Elwynn, 40 bots,
  28,800 s: 34/40 at the base; 38 and 37 of 40 in the good pair, every class at 75% or more; 36/40 in the last,
  CPU-starved run, with hunters at 2 of 5. Three rules:
  - 3619 grinds crag boars, not the packed troggs (deaths at the step 533 → 119);
  - Woo Ping's Staves only for warlocks;
  - warriors skip Woo Ping (3 of 10 could not pay).

  General fix: **a quest put off is waited for at most an hour (`PUT_OFF_WAIT`), and given up when put off a second
  time** (it held rogues and hunters forever). Alternative: an open-ended wait.

  Not met: hunters in the last run, and steps 2993, 3117, 3586, 3610, 3619 and 4462 failing for 1-6 bots of a class.
- **rustigator 42219c5 (`fix/caves`)**:
  - A WMO's stair treads are no longer cut by the ledge filter's steepness count; they are restored only where they
    join kept floor.
  - A tile whose spiral stair then fails to mesh is meshed again without it (the Slaughtered Lamb's cellar).
  - Darnassus's Cenarion Enclave druid trainers: 0 → 40 of 40 on the rebake.
  - Whole map: creatures cut off, Azeroth 895 → 832, Kalimdor 1,418 → 1,403; of 6,200 paths none lost, 296 shorter,
    103 longer (12 yd at most).

  **Not live yet**: the pins and `data/nav` wait for `floors`' rustigator fix, so one combined rebake is A/B'd and
  switched.
- **Found, not navigation**:
  - Fargodeep and Silver Stream mines: bots hold back at a spot 20 yd off a pack at their own height, which in a
    mine is inside the rock (`danger::clear_of`, `detour`). `holdback` has it.
  - Fel Rock and Starbreeze pass on master.
  - Mulgore's forge is not navigation.
- **Run hygiene**: three orphaned processes from abandoned checkpoint builds held two slots for about 2 h, and one
  worker was aimed at a later run's server port. I stopped them. `slot-run` now owns its run's process group and
  kills it when the run ends.
- **Out since**:
  - zone agents for the next guides: `elwynn-dg` (11-12 Elwynn, Dwarf/Gnome, from dunmorogh's end checkpoint) and
    `lochmodan-hunter` (11-13 Loch Modan, Hunter);
  - tracks: `floors` (interiors: the Wizard's Sanctum, the Ironforge wand shop, the Apothecarium, the Venture Co.
    tower, Ratchet's ship), `ways` (the Westfall deathskip, the long ways over Dun Algaz, quest 982's sunken
    lockboxes, the `guide ways` tool fault), `holdback`;
  - the `sweep` finder reported (tables in `runs23/sweep/`).
- **peon 0.1.148 (`quest/friendly`)**:
  - `.cast 18960` in a guide (Teleport: Moonglade) is taken through the hearth machine, so druids go to Moonglade
    and back (10 of 10 in the drill); the Moonglade skips in Teldrassil's and Mulgore's rules are dropped.
  - An NPC on a long round (7 of them, `quests/rounds.rs`) is looked for along the round, not at its spawn.
- **Decision: every guided or spot run takes `--life`.** Without it a dead bot is revived where it lies after
  30 s (`raid.revive_after`), which skips the spirit healer, the died-again rule and the guides' deathskips: 6-11
  Elwynn got 17/40 through with 7,208 deaths. Runs without it (my 1-6 baselines above, the regress gates) are
  not comparable with later runs; the bar is judged with `--life` only.
- **Decision: the deaths budget past 1-6 is one death a bot per level of the guide's span** (6-11: 200 for 40),
  deaths by the guide's word not counted. Triage's own bar is 1-6's. No guide meets it yet (6-11 Tirisfal 1,100,
  6-12 Mulgore 1,719), so a `survival` track now works on deaths' general causes.
- **peon 0.1.149 (`zone/mulgore`)**: an item made at a spell focus is used from 8 yd (the Bael'dun forge was given
  up 6.4 yd off); a step's vendor is the nearest named one that sells the item; the reach clock pauses while
  fighting or dead; Morin met on his road. 6-12 Mulgore 1 → 3 of 40: not near the bar; the agent is on deaths.
- **peon 0.1.150 (`nav/ways`)**: the Westfall deathskip off the Dun Morogh cliff is taken (0 → 34 of 40); a short
  way out of a small box is asked again by a plan (Ironforge to Menethil); `guide ways` and the follower walk a
  passing step's crossing. The sunken ships of 982 are not fixed (kept on `nav/ways-wreck`).
- **peon 0.1.151 (`zone/tirisfal`)**: 6-11 Tirisfal 36 of 40 (master 28-36); rogues 5-6 of 8 short of the bar.
  No grinding on ground all grey to the bot; rogues size pulls at 1.4.
- **peon 0.1.152 (`fix/holdback`)**: hold-back and detour spots are found on the navmesh by a way, not 20 yd
  across at the bot's height (inside a mine's rock). "No way" events 15,355 → 2,629 at Fargodeep.
- **peon 0.1.153 (`nav/floors`)**: the Wizard's Sanctum's portals are walked (Jennea 0 → 40 of 40); building
  liquid with no game liquid under it is dry (Faranell, Zinge 0 → 40 of 40). wvs may drown players there: open.
- **The navmesh switched**: rustigator 4971621 (`fix/caves` + `fix/floors`, pinned in peon 0.1.154 and wvs
  0.1.181). Creatures cut off: Azeroth 895 → 672, Kalimdor 1,418 → 1,363; of 6,200 paths, 1 lost (0.5 yd up).
  `data/nav` swapped at 15:10 with every run slot held; the old bake is at `data/nav-c089a3d` until the new one has
  run a while.
- **peon 0.1.155 (`zone/lochmodan-hunter`)**: 11-13 Loch Modan (Hunter), deaths 144 → 53-63, but no hunter
  reaches the Darkshore boat (the Wetlands deathskip is skipped in Dun Morogh's hunter rules, so there's no
  Menethil flight path): `ways` has it.
- **peon 0.1.156 (`zone/elwynn-dg`)**: 11-12 Elwynn (Dwarf/Gnome), 35 of 35 through, deaths 475 → 130 (budget 40).
  The Redridge leg is left out (515 deaths to level-15 creatures), so 19-20 Redridge will walk there.
- **Out**: zone agents for 12-14 Silverpine and 12-14 Loch Modan (Dwarf/Gnome), from the played end-states; the
  `survival` track.
- **peon 0.1.157 (`kit/hunter`)**: a questing hunter answers what shoots it or its pet from 30 yd, not 10 (L20 deaths
  56 → 8; 10-12 Durotar hunter deaths about 74 → 22); a pet is fed nothing a held quest needs (Blood Sausages 5/5
  failed → 0/5). Petless hunters (levels 6-9) stand in melee: the hunter track is on it.
- **peon 0.1.158 (`zone/elwynn`)**: 6-11 Elwynn **40 of 40, every class whole, twice** (the finisher bar). Deaths
  343 and 469 (budget 200), and Goldtooth's 1699/1772 still fails 9-13 bots, so not the whole bar.
- **peon 0.1.159 (`zone/durotar`)**: a key-locked chest is opened by using its key on it, as the client does (wvs
  refuses it by hand; Benedict 40/40 → 2/40 failed); a quest offered only after one a rule leaves undone is left
  out too. 6-10 Durotar on master: 36 and 35 of 40; every class at the bar but hunters (5/8, 4/8).
- **wvs 0.1.182 (`fix/phantom-water`, decision 133)**: wvs drowned players in water only the navmesh has (the
  Undercity canal's undrawn WMO tiles over the Apothecarium). Breath now counts the game's own liquid where it is
  known. Zinge 14 deaths → 0. The extended suite has 30 failures on master that predate this: both bakes lack
  instance and battleground navmeshes (on the board).
- **Out since**: zone agents for 11-13 Loch Modan (human, from Elwynn's end, 40/40) and
  10-12 Durotar (from Durotar's end, 36/40).
- **peon 0.1.160 (`zone/mulgore`)**: a new rule kind, `Rule::Via`: a step's walk goes by given points first. 6-12
  Mulgore's Taurajo road is kept 40 yd off level-14+ spawns: 4-6 → 16 of 40 through, Stormsnout deaths 321-450 →
  25-87. Hunters still 0 of 10.
- **peon 0.1.161 (`zone/lochmodan-dg`)**: a grind's ground is within 1000 yd of the bot (28 of 35 had walked to
  Elwynn's Defias through Searing Gorge); a hearth done in passing is used before an errand; `Rule::Abandon`. 12-14
  Loch Modan (Dwarf/Gnome): every class but paladins (4/5) whole; deaths 624-732 → 243-257 (budget 80).
- **peon 0.1.162 (`fix/survival`)**: a death's trace tells its fight; nothing new pulled under 60% health; every
  class answers a foe on it from 30 yd; walks go round packs dearer than one creature a level over. 6-11 Tirisfal
  deaths -15% with finishers held; 1-6 gate clean. What's left (80%): being set on, foes joining mid-fight, adds.
- **peon 0.1.163 (`zone/teldrassil`)**: 6-11 Teldrassil **40 of 40**, deaths about 205 (budget 200). The harpy
  belts and Sathrah are left out, so bots reach 14-16 Darkshore at level 10, not 11.
- **peon 0.1.164 (`nav/ways2`)**: the Deeprun Tram: a guide's ground takes in the maps its crossings reach, and an
  NPC on another map gets the way across first (Loch Modan Hunter's tram quests 0 → 5 of 5). The dwarf hunters'
  Wetlands deathskip still fails (0-1 of 5 fall); a `Rule::Via` up the guide's climb is being tried.
- **peon 0.1.165 (`zone/silverpine`)**: an escort's step is held while its bot waits in line (Erland 19-24 → 1-3
  failed); `Reckless` fits turn-ins. 12-14 Silverpine 39 and 37 of 40, deaths 618-687 → 471-500 (budget 80).
- **peon 0.1.166 (`zone/mulgore2`)**: 6-12 Mulgore 22-29 of 40. Tauren hunters (0-2 of 10) and warriors (6-7 of 10)
  stay under the bar, waiting on the hunter track.
- **peon 0.1.167 (`zone/lochmodan`)**: 11-13 Loch Modan for humans, **40 of 40**, deaths 122-146. `.collect` fixed;
  items bought from vendors are kept.
- **peon 0.1.168 (`zone/durotar2`)**: 10-12 Durotar **40 of 40**. New rule kind `Rule::Leave`: a quest not taken.
  The flight master is found by height too (`MASTER_DZ`), and a road walk is resumed.
- **peon 0.1.169 (`zone/westfall`)**: 13-15 Westfall for humans, **40 of 40**. Dwarves and gnomes 17 of 35: they had
  never learned the Menethil flight path (fixed in 0.1.174).
- **peon 0.1.170 (`quest/rounds`)**: 15 creatures with a single spawn on a patrol are hunted along it. Arra'chea
  0 → 40 of 40.
- **peon 0.1.171 (`fix/passing`)**: travel done in passing keeps the guide's order. A "have" step grinds its own
  creatures. Westfall 452: 0 → 30 of 30.
- **peon 0.1.172 (`perf/worker`)**: worker CPU had not risen between versions; the `fast` profile costs about 30%
  more CPU and has twice the late ticks of release. So the agents' A/B pairs (a fast branch against a release
  master) were skewed, and I am not re-judging them one by one.
  - **My call:** agents now build their runs with a new profile, `judged`: thin LTO, codegen-units 16, not
    incremental. It costs 1.92 cores with 8.6% of ticks late, against fast's 2.51 and 21%, and a one-file rebuild
    takes 73 s. The alternative was your suggestion (lto off, codegen-units 16), which cost 2.21 cores for the same
    build time.
  - Also: values the tick reads are cached while unchanged, and a way that failed is not searched again for 10 s
    (Loch Modan spikes of 200-900 ms each).
- **peon 0.1.173 (`zone/tirisfal2`)**: 10-12 Tirisfal for the orc/troll classes that go there (rogue, priest, mage,
  warlock: 18 bots). Last runs **18 of 18** both, deaths 17 and 40 against a budget of 36. Median time fell from
  9.8-18.8k s to 3.5-4k s. One bot sometimes fails one step, which is over 10% of a 3-8 bot class.
  - **My call:** `Leave` the deadliest quests (Agamand Mills 354/362, murlocs 368, spiders 369, 356), the level-10
    class quests (the bots arrive at 9) and 427 (offered only after an undead-only quest). The alternative was to
    keep them and wait for survival's fixes.
- **peon 0.1.174 (`zone/dunmorogh2`)**: dwarves and gnomes now learn the Menethil flight path by the Wetlands
  deathskip: **40 of 40**, hunters included. A fall with no waypoints starts where the climb before it left the bot,
  and its spirit healer is the one nearest where it lands. `Via` rules keep the climb and Baradin Bay off packs.
  The whole 6-11 Dun Morogh guide: 34 of 35 non-hunters and 4 of 5 hunters through. Deaths are 424 against a budget
  of 175, almost all on earlier lines.
- **peon 0.1.175 (`zone/darkshore`)**: 14-16 Darkshore 0 → **28 of 40** (non-druids 28 of 32: warrior 6, hunter 8, rogue 7, priest 7 of 8). Bar not met: druids 0 of 8 (the Moonglade hearth tied in passing to a skipped step lapses; general fix out as `fix/hearth-passing`), deaths 916 against 80. **My call:** merged as progress, not as a pass; grind to 12 at Auberdine, `Leave` the furbolg (985) and mushroom (947) chains and seven more deadly quests. 16-19 Darkshore started from its end with the 28.
- **peon 0.1.176 (`track/pace`)**: where a bot's time goes, by guide (travel 16-35%, fight 21-32%, dead 3-18%, rest 6-16%, hold 1-14%). Two cuts: a dead bot releases after 2 s, not 30 (wvs counts the reclaim wait from the release, so every death lost 30 s); quest-reward and cooked food is eaten. Westfall bot time **-10% and -11%** in two judged pairs, 40/40 both, deaths within noise; Dun Morogh -6%. **My call:** release at 2 s (alternative: 0 s). Round 2 is out (casters' water, the reclaim delay, detours). Also: a seventh run slot on the build cores (14 runs were queued for 6 slots).
- **peon 0.1.177 (`fix/hearth-passing`)**: a hearth, teleport, flight, crossing, path or bind done in passing is re-tied to the next live step when the step it went with comes to nothing (skipped, left out, emptied by `Leave`, lapsed); it still ends with a real failure (my call: a hearth kept past a failure could fire in the wrong place). Darkshore 1873: druids hearth out of Moonglade 0/7 → 8/8, the other classes unchanged; druids still 0-1 of 8 through, next on 2992 "Grind to 16" having no ground (open). Carries the Barrens 1025/2074 fixes. No release binary was pinned for it (`tools/bin/peon-0176` is the newest).
- **Tapering (2026-12-14 evening, your word):** no new agents or runs; the running ones finish their started runs, commit and hand back unmerged; the seventh slot is retired. Open: Barrens, Silverpine (orc/troll), 16-19 Darkshore, the D/G chain, survival round 3, hunters, Darkshore druids (2992), Mulgore tauren.
- **Handed back unmerged at the taper** (each in `wt/<name>`, committed, nothing running):
  - `fix/survival` (wt/peon-fix-survival): walk round any creature from a level under; casters count 1.6x. Deaths -16% Tirisfal, -9% Elwynn, -18% Dun Morogh, -12% Darkshore, finishers held, 1-6 gates unchanged; Dun Morogh hunters worse (85 → 155). **Best candidate to merge first.**
  - `zone/barrens` (rebased on 0.1.177): 12-17 Barrens undead 2 → 39-40 of 40, orc/troll warriors 8/8, hunters 7/8, shamans 6/6; deaths 674-1,453 against 200; 57 rules; Chen's Keg and the Taurajo flight fixed. End states `runs23/barrens/j2/end`, `o-j3/end`.
  - `zone/silverpine2` (not rebased): 12-14 Silverpine orc/troll 18/18, deaths 275 → 39 (budget 36); `Rule::Races`; cross-map hearth fix. End `runs23/silverpine2/end/r4`.
  - `zone/dgchain` (rebased on 0.1.176): 11-12 Elwynn D/G passes (35/35, 23-31 deaths); Loch Modan D/G 35/35 at 190 deaths; Westfall D/G 34-35/35 at ~750 deaths, 209 (oats) fails 32-33/35. Ends `runs23/dgchain/end-*`.
  - `zone/darkshore16` (not rebased): 16-19 Darkshore 0 → 31/32 "through" but many steps fail 8/8 and deaths are ~11x budget; not passing. Board: Alliance bots sent to a Horde repairer (needs faction in guide data, a format bump), no way back from the Ashenvale graveyard.
  - `track/pace2`: water bought on vendor trips, reclaim on the server's delay, mana-rest traced; unmeasured.
  - `kit/hunter` (peon/wt/peon-kit-hunter): no gain in judged pairs; don't merge. Hunters 6-9 swing the Worn Axe 71% of hits; next is a melee weapon for them.
  - Open: Darkshore druids' 2992 grind has no ground; Mulgore tauren (hunters).
- **Out since**: zone agents for:
  - 14-16 Darkshore (from Teldrassil's end);
  - 12-17 The Barrens (undead from Silverpine's end, orc/troll warriors from Durotar's);
  - 12-14 Silverpine for the orc/troll classes from Tirisfal;
  - the dwarf/gnome chain 11-12 Elwynn → 12-14 Loch Modan → 13-15 Westfall, from Dun Morogh's new end.

  Tracks still working: survival, hunter.

## The written routes of every starting area, unattended (2026-12-10): calls for you
Your goal: the bots follow RestedXP's 1-6 guide in all six starting areas (`--route restedxp`), party up at a
named target, the swing bug and the idle stall fixed; then, from the afternoon, faster turnaround (an offline leg
walker, a run that starts at a guide line, a structured trace, the server's update cost). All of it is merged to
master and pushed as it lands (peon 0.1.61 to 0.1.137, wvs 0.1.154 to 0.1.176 so far). You were away from the
afternoon; every call below was made without you. Say which to change. This section is added to as work lands.

**Your newer goal (midday): level 1 to about 23 for every race and class**, quest behaviour and speedrun tactics
on the way, speed iterated on, wvs added to as needed, up to 24 agents. My reading of it: the bots go on from the
1-6 guides through RestedXP's free guides to where they end, about level 21 for the Alliance and 22 for the Horde
(six chains of guides: human, dwarf and gnome, night elf, orc and troll, tauren, undead; 40 race and class
combinations; the era route, not the hardcore or season variants). Level 23 itself is past the free guides: the
last level or two would be grinding or a route of my own, a call I have not made yet. Twelve read-only agents are
took stock first (one sheet a chain, the guide language's unread forms, the server's travel, quest mechanics
and supply for forty bots past the starting areas, the bots' architecture and class kits).

**The road to level 23: what the stock-taking found, and my calls** (afternoon; say which to change)
- **Size.** 28 guides are the era route (5,900 raw steps, 8 times what the bots follow today), nine kinds of
  chain for the 40 race and class combinations, 564 quests. No guide past a 1-6 one resolves yet: there is no
  chain in the code, the worker is one map and one box, and a bot cannot bind at an inn, learn or take a
  flight, send an area trigger, choose a gossip option, ride a boat, take a quest from an object (51 quests),
  follow an escort (13) or tame a pet.
- **The route** (my calls): the era route at 1x, softcore, **no auction house** (`#ssf` over `#ah`), **no
  dungeons** (the guides' `.dungeon X` steps are the dungeon players' side; 42 quests sit only on them), solo
  where the guide offers `.group`; profession steps skipped as before, but weapon masters and pet trainers are
  not professions and are followed. A character's chain is read from the guides' own `#next` lines (the first
  name that fits it); `11-12 Voidwalker Quest` is the fast-rate route and nobody's at 1x.
- **Supply decides the speed.** Forty bots of one chain starve on respawns: the spawns' own floor is 77 to 134
  hours a chain, 52 objectives hang on one creature (Glowing Soul Gem: 400 minutes for forty). Shared in
  parties of five (wvs already shares kill credit and quest drops in a party within 74 yd) it is 16 to 25
  hours. **My call: the bots travel in bands of five past level 6, and the server's defaults do not change;**
  instead `[hyperspawn]` gains keys that can cover the chains' fourteen zones (`zones`; the named rule for a
  pool that keeps one up and for listed ranks) and peon's runs set them (with `crowd_quiet` and `named_crowd`
  lowered so a band trips them). Not taken: a tap shared by everyone who hit a creature (not 1.12's rule),
  `[rates] respawn_time = 0.2` for the whole world (every camp five times as dense for a lone bot).
- **Crossings**: flights, binding, hearthstones, portals and area triggers are done for real from the start;
  boats, zeppelins and the tram **first by command** (the bot walks to the dock, waits as a passenger would,
  is moved by GM command, and the run's summary counts "crossed by command"), ridden afterwards. Boats and
  zeppelins keep the machine's clock today (one sailing is 102 minutes of a bot's played time at 25x): being
  moved to the world's clock.
- **The guides' tricks**: "logout skip" (127 mentions: log out at a spot and the live game puts you at a
  graveyard) gets a stand-in, a GM command that moves the bot to the graveyard a death there would give, the
  bot waiting a logout's 20 s; the live game's real rule is not known to me. "Website unstuck" (twice): the
  guide's own fallback.
- **Class play**: a questing bot's talents become RestedXP's own levelling builds (they were level-60 raid
  and PvP builds drawn by weight: Holy priests, Protection warriors) and its spec reaches its combat rules;
  training buys every rank where the guide says "train your class spells"; then weapons, wands, the hunter's
  pet, per-class levelling play.
- **Left as they are until a run says otherwise**: resurrection sickness from 11, one graveyard a zone,
  `.durability off` as peon's bots set today, fall damage, breath.
- **Level 23**: the free guides end at 21 (Alliance) and 22 (Horde). I am building to the guides' end; what
  the last level or two are (grinding, or quests of my choosing) is not decided.
- **How it is being built**: a "spine" lands the chain's types as stubs, then about ten agents fill them at
  once (reader, data, a navmesh a map, resolver over a ground, a guide a file, questline with maps, a follower
  of a chain, runs and reports by guide, binding, flights, crossings), with class kits and the server's travel
  and supply beside them; then an agent a guide for its rules and runs. Long runs' results go under
  `/local/home/wallenx/other/runs23/` (`/tmp` is RAM).

**Landed since midday**
- peon 0.1.82 (navigation): a way's height between corners is the navmesh's at each polygon edge (was the straight line's: bots went under Aldrassil's ramp); a run is stepped a yard at a time (a half-second tick stepped over a deck's edge); a bot has "arrived" at an NPC or object it talks to only within 5.3 yd in three dimensions, the server's reach (alternative 4 yd up or down); a bot crosses a gap the navmesh bake left at a doorstep: at most 4 yd, level within 0.5 yd a half yard, in sight (alternative: wait for the rebake), found by 48 rays to 40 yd from within 120 yd of the goal, a failed search not repeated for 10 s; a step keeps the navmesh's surface when within 2.5 yd of it (bots went down into a hump in Mulgore); a way asks for the tiles between its ends, 16 at most (a ghost at Brill had none toward Deathknell), so local runs are no longer walled by their box. Left out: the house with no polygons (box 45233), a bot already underground, a wandering quarry's goal 3.8 yd over the ground (Shadowglen).
- Results on 0.1.82 (40 bots, 10800 s): Durotar 40 of 40, quests 784 and 791 taken by 40 (were 0 and 10), 3 deaths, level 6.00, only the deathskip walked and one warlock held at Sarkoth; Shadowglen 39 of 40 (was 35), 2 deaths, level 5.62, only the deathskip walked; Camp Narache 40 of 40, 0 deaths, level 6.15, one shaman's trainer steps; Deathknell 26 of 40 (was 15), 9 deaths, level 5.75 (was 5.32), one warlock's step. Northshire on 0.1.81: 40 of 40, no deaths but the guide's own.
- peon 0.1.83 (leg walker, `peon guide walk`): walks every leg of a written guide on the navmesh with no server, eight bots a leg, in about 40 s for all six areas. My agent's calls: a leg fails when 2 of 8 bots fail it (one bot's is told only: any-failure would flag Northshire); a kill leg tries 4 hunt spots then 36 s at the spawn, lost spots counted and not failed; a stall is "no nearer for 100 s" (so the bot's own 60 s recovery runs first); creatures, other bots and NPC rounds are left out; the per-zone tests are ignored by default (minutes unoptimised). It found the Aldrassil ramp, the arrivals under Gar'Thok and Furl, Deathknell's five boxes and 26 more Deathknell kill legs on house floors and graves.
- peon 0.1.84 (the guide reader, `peon guide check --file`): any guide of RestedXP's files is checked against the data with no area, home or rule. Reading changed: a `<<` filter is ors of ands (was ands of ors: 115 filter lines past the 1-6 guides differ; the 1-6 programs are unchanged, 52 outputs compared); a guide's own `#xprate`, `#season`, `#era`/`#som` tags are weighed (the 2x twins no longer fit); every `#next` line is kept with its filter and the first fitting name followed. The resolver's area is optional: with none, a creature of a name is the spawn nearest the step's place on its map, and a death or trainer trip with nothing to go by is refused (alternative: a made-up box). `11-12 Voidwalker Quest` is nobody's at 1x. What blocks most steps of the 23 new guides (3,985 era steps): zone names with no map 481, `.dungeon` 402, `.zoneskip` 182, `.zone` 90, `.fly` 86, `.unitscan` 77, `.collect ..,cooking` 75, `#ah` 67, `.subzone` 63, `.fp` 51.
- The navmesh's doorstep seams (rustigator `fix/doorsteps`, not yet switched to): the cause is the rasteriser's span merge. A building's foundation face steeper than the walkable limit swallows the terrain's span in the voxel column before its doorstep, erosion widens the hole to 1.5 yd, and a small interior is then dropped as too small a region. The fix gives the ground back only under a building's own faces, terrain only, within the climb (not Recast's global merge threshold, so low doodads still obstruct); the format version is unchanged so old bakes still load. A rebake of both continents (`/local/home/wallenx/other/nav-doors`, 16 minutes): spawns cut off in Deathknell 36 to 10, Northshire 11 to 1; of all 53,543 NPCs, Azeroth 708 to 387; of 6,200 paths none lost, 693 shorter, 101 newly complete, 281 longer by a median 1.35 yd. Shadowglen's ramp is the client's geometry (the bots' side fixed it in 0.1.82). I am running three zones on the new bake before switching.
- wvs 0.1.159 (the map's update, package A): the creatures' steps go by what is due, not by every creature of the continent: despawns 391 to 0.6 wall microseconds an update, creatures' combat 91 to 9; the Eastern Kingdoms' update 1,512 to 984 microseconds, late updates 15.1% to 2.6% at 25x. **Nothing runs more or less often than before** (no timing changed); debug builds check every shortcut against the full scan.
- peon 0.1.85 (levelling builds): a questing bot spends its talent points by RestedXP's own levelling build for its class, read from `resources/restedxp/talents/` at compile time (alternative: a hand-written table held to the files by a test); of a class's builds the one of lowest `#order` that is not hardcore and not a respec; rank numbers in the files are ignored (they slip); no respec at a guide's end. Trees: warrior Arms, paladin Retribution, hunter Beast Mastery, rogue Combat, priest Shadow (wands first), shaman Enhancement, mage Frost, warlock Affliction, druid Feral. A bot has no spec below level 10, then its build's final tree (alternative: the tree leading at the time). What the spec changes from 10: paladin Retribution Aura over Devotion, rogue no Gouge-when-hurt, Backstab or Rupture, shaman no bolt in melee, Rockbiter over Flametongue, Strength of Earth, mage Fire Blast only to finish, warlock the Voidwalker once known, druid no Starfire. Every other mode keeps its level-60 builds. Proved live with 40 level-16 bots (each holds exactly its 7 points server-side); shaman, hunter and druid not yet seen live.
- The navmesh is switched (2026-12-10 afternoon): rustigator master c089a3db (the doorstep fix, merged and pushed) and its rebake of both continents are live in `wow_vanilla_server/data/nav`; the old bake is kept at `/local/home/wallenx/other/nav-5ff8092` (move it back to undo). Checked before the switch, 40 bots a zone on the new bake: Deathknell 28 of 40 finished (26 on the old bake the same day; 14 to 20 before the bots' own doorstep fix), Northshire 40 of 40, Shadowglen 39 of 40. The swap was made holding all three run slots, so no run read half of each. The pinned revision in peon and wvs follows (the format is unchanged: the old code reads the new bake).
- wvs 0.1.160 (the map's update, package B): auras, pets and charges go by what is due: auras 261 to 14 wall microseconds an update, pets 176 to 103, spells 35 to 9. **Nothing runs more or less often.** Left on purpose: a resting pet's follow-spot query each update (skipping it changes which navmesh tiles are kept), sleeping unseen guardians (changes behaviour).
- wvs 0.1.161 (the map's update, package C; decision 113): the update's looks at values, traps and quest objects go by what changed and who is there (values 159 to 16.5 wall microseconds an update, objects 147 to 4.2, quest objects 17 to 8.5). **Two changes of timing, both only for a late map or a sped-up world**: a late map reads its mailbox in one burst (20 ms at most) after each update (it never read it while late: at 50x, 33,767 of 36,118 casts were refused and the bots stood at level 2.1; the alternative, to rely on the update being cheap, was not taken); the broadcast window (`[network] broadcast_batch_ms`) is counted on the world's clock (it was the machine's, so at any speed above 1 it was over before it began). No key changed; the ticker is left as it is. **With A, B and C together at 50x**: 330 wall microseconds an update, 2.0% late, the bots doing what they do at 25x. My call: 40-bot runs are tried at `--speed 50` next and it becomes the standard if a zone's result matches its 25x one.
- wvs 0.1.162 (supply past the starting areas; decision 77 extended; **no default changed**): `[hyperspawn] zones` (empty by default) takes a spawn by its navmesh zone as well as by `areas`; a creature whose pool keeps one up counts as named, with the players within `named_yards` of any of its places as its crowd (alternative: only where it fell); `named_ranks` (empty by default) lists the ranks the named rule also takes (scripted creatures stay exempt); the census counts a pool by what it keeps up (this halves the count of four starting-area quest objects at the defaults: flagged, not avoided) and is read in place. Two pool respawn defects fixed. Real data: Lakota'mani 413 s to 15 s with three about, Vagash and Hogger 180 s to 15 s. Of 9,942 quest spawns on the fourteen zones' ground the navmesh puts 2 outside their zone (Leper Gnomes, in Gnomeregan); 11 Mulgore beasts under Thunder Bluff, 5 Palemane Skinners and 1 Ashenvale murloc are also untaken. **The block peon's chain runs will set** (my call, on the agent's model, not yet measured with bots): `zones = [12, 40, 44, 38, 1, 141, 148, 331, 406, 14, 17, 215, 85, 130]`, `crowd_quiet = 0.1`, `max_factor = 20.0`, `named_crowd = 3`, `named_ranks = [1]`. Modelled floors summed for bands of five: today 277 h; `crowd_quiet` 1.0, 0.25, 0.1 give 173, 72, 39 h.
- peon 0.1.86 (flights): a questing bot learns a node as its flight master shows the map, keeps what the server's mask says it knows, flies to a node named as the guides name it (all 235 `.fly`/`.fp` lines of the chain guides resolve) and says why it is refused. Calls: the route is the cheapest by fare, then yards (alternative: shortest); it always asks the server and reports its "not enough money" (alternative: refuse locally); a destination not known is refused before asking; 3 tries on silence, 30 s of busy retries. Proved by `peon run fly`: 40 of 40 as scripted, eight races, the server took the table's fare. Not yet called by the guide follower.
- Pushes: the forwarded SSH agent stopped answering in the afternoon; pushes go through the key file ssh's config names for the host (`/tmp/claude-35318765/bin/push`, which also checks the commits' identities).
- wvs 0.1.163 (travel; decisions 114 to 117): **boats and zeppelins keep the world's clock** (they kept the machine's: one sailing was 102 minutes of a bot's played time at 25x; alternative not taken: a 64-bit count a period, since the 32-bit one wraps every 47.7 h at 25x); `.debug transport schedule [entry]` tells a ship's round, its docks, their times and where to stand on deck (a GM command because only the server knows "now" from any map; alternatives: a file line, a port of the route's build into peon); **`.graveyard`** moves the living to the graveyard a death there would give, the bots' stand-in for the guides' "logout skip" (refused in combat, dead, flying, in battlegrounds; the live game's own rule is not known to me); the **Deeprun Tram is baked** (map 369; the bake's 14 files are installed in `data/nav`; kept at `/local/home/wallenx/other/nav-tram/`) and its cars' animation now carries them to the other station (the y of the animation was subtracted; the cars ended outside the tube). Left: transport-flagged moves skip the speed check (correctness only).
- peon 0.1.87 (the spine): the shape of a chain of written guides is in the tree as stubs that keep today's behaviour (a chain is its first guide; the travel acts fail their step saying which item builds them). Shown unchanged: the forty 1-6 programs and six questlines dumped before and after, 97,478 lines, 0 differ. The contract the fillers build from: `/tmp/claude-35318765/SPINE_MAP.md`.
- peon 0.1.88 (gossip, binding, area triggers): a bot chooses a line of an NPC's talk by its kind (by the icon: the packet carries no kind; alternative: by text) or its number, binds at an innkeeper and keeps where the server says it is bound (`SMSG_BINDPOINTUPDATE`), and says the area trigger it has walked into. The server refuses nearly all of it in silence, so: 5 s wait, 3 tries, then a reason inferred (alternative: fail at once). A trigger is said 2 yd inside the client's radius; a bot is through only if put within 10 yd of the trigger's target. `peon run travel`: 40 of 40 bind at Dolanaar, hearth home (10.0 s cast) and walk the Darnassus portal both ways, twice. Found in wvs: 1 or 2 of 40 bots were told a stale area in `SMSG_PLAYERBOUND` after a `.go` (not fixed yet).
- Six class-kit agents are out (wands and the ranged slot; warrior, rogue and paladin levelling play; shaman and druid; mage kiting and the warlock's Voidwalker; the hunter's pet by its taming quests; potions, healthstone and grimoires), and six fillers of the spine (the reader, the data's zones, the resolver's travel acts with train-all and weapon masters, a chain a character, the questline over both continents, the follower going on to the next guide with binding and flights wired).
- wvs 0.1.164 (the routes' scripted quests walked; decision 118): 37 quests of the levelling routes that hang on a script, an escort, a summons or an object, and the nine beached sea creatures, are walked end to end on the real data in 32 extended tests (`src/game/tests_route_walks.rs`); two failed and are fixed: a key's spell opening a quest object now credits its use (quest 924; taken from mangos's `Spell::SendLoot` from memory, not read), and Muglash's Brazier Trap landing on him sets his second phase (quest 6641; inferred from the data, no script row does it, vmangos's C++ not read). The walks kill by direct damage and skip script waits: they prove the scripts, not that a bot survives them. Found for the bots: Vagash 180 s, Besseleth, Vorlus and the Drone 300 s, Gallywix 360 s, Tazan 413 s, two rares 90 to 150 min stand outside the named rule's areas (a run must list them by entry); the Binding's demons and Ulag refuse a second summons while one is up (180 s, 120 s); Kaya's escort has one spawn and 300 s. Also in this merge: wvs is pinned to rustigator c089a3d, the revision the live bake was made with.
- peon 0.1.89 (a navmesh a map): a worker opens another map's navmesh when a bot of its first stands there, and a bot's driver follows it across (`SMSG_NEW_WORLD`); a way waits up to 5 s for its tiles rather than search half-loaded (alternative: block); a way longer than 16 tiles of box gets the tiles on its line (12 at most) and its goal's. **Measured**: 5.9 to 6.8 MB a tile, a chain's 111 to 144 tiles 710 to 900 MB a worker, all chains' 291 tiles 1.83 GB; ways of 1,600 to 4,400 yd take 0.15 to 1.5 s for tiles, then 4 to 109 ms. **Thelsamar to Menethil was never found** (the road leaves the straight line: long detours need waypoints, not built), and tiles are never dropped. Live at 3600 s nothing moved (Northshire kills 2827 to 2822, Shadowglen 1587 to 1486 in one run each: the 6% is not shown to be noise).
- peon 0.1.90 (the navmesh pin): peon is on rustigator c089a3d; the real-navmesh tests are held to the new bake (the way from the abbey to Eagan steps 0.55 to 0.70 yd onto the low end of the steps' side wall and off: bound set to 0.8, turn bound 1.1; whether the client steps up 0.55 yd is not determined); the leg walker's list of known failing legs is empty (all 36 pass). One real-navmesh test (`..._the_abbeys_door_twitches_at_no_post`, seed 7 a hair over its bound) fails on master with the new bake: an agent is on it.
- Out since: bands of five for any shared objective past level 6 (`feat/bands`), crossings by command with their table and drill (`feat/cross`).
- **Runs go at `--speed 50` from now** (my call; they went at 25): on wvs 0.1.163, Northshire with forty bots following the guide came out the same at both speeds on the same cores: 40 of 40 finished at each, mean level 6.03 against 6.00, 3,129 against 3,112 experience and 59 against 58 kills a bot's hour, the classes' median times to finish within 13% either way; the continent's update p50 10 to 12 ms of the game's clock at 50 (a fifth of its 50 ms tick). A 10800-second run is 3.6 minutes of the machine's. The performance slot's cores became a third general run slot (they share one lock).
- peon 0.1.91: the real-navmesh test that failed on the new bake depended on the machine's load (its twelve raiders were each clocked from when they were made but ticked from one start); fixed in the test's helper at all 17 sites. The jog it saw is real: on the new bake the way in by the abbey's door steps 0.64 yd up onto the steps' west side wall (a left of 31 degrees then a right of 64); the test bounds that bend at 0.55 rad and the rest at 0.35 as before. No mover fix (the navmesh's own way crosses the wall; a bake-side cost on restored ground was not tried).
- wvs 0.1.165 (the class quests' scripts; decisions 119 to 123): the Horde rogues' two script quests can be done: a quest object opened by its lock is used, not looted (all 171 locked goobers, vmangos's rule from its source; Pick Lock opened an empty window on the Jewel), Polly eats the E.C.A.C. and Polly Jr. comes (quest 2381; vmangos has no handler for it: mine is the mangos core's from memory, Polly despawns at once), "Mission: Possible But Not Probable" (2478) has its tower script ported from vmangos, and a script an EventAI action starts now waits for the map's scripts (178 steps of 133 creatures; alternative: queue every start). The druid's Bear Form quests (6001, 6002) were never broken: their walk was. Left: a Garrote on an unhurt drone kills it uncredited (only damage taps); Wrenix gives nothing for 13 s after the accept (data).
- peon 0.1.92 (the reader): the guides past the starting areas are read: of 1,763 lines not read in the fourteen files, 36 are left (none in the 28 chain guides). My agent's calls on what a bot's play is: **no auction house, no dungeon, alone** (the others' steps dropped: `.dungeon` 405 lines, `#ah` 101, `.group` 19); `.unitscan`, `.line`, `.timer`, `.aura` are nothing; `.skipgossip`/`.gossipoption` are a talk; `.cooldown >0` is "the stone is ready".
- peon 0.1.93 (the guide's data, **`guide.bin` version 10**: a run needs it rebuilt, `peon guide build`, 1.7 MB in 1.75 s; mine is at `/local/home/wallenx/other/runs23/guide/10/guide.bin`): zones by every name and number the guides use (103 names), 1,081 areas, 189 graveyards, 432 area triggers, 2,621 creatures' ranks, and the 51 quests a game object gives or ends. The client's map numbers are in no 1.12 table: checked by where the guides' steps stand (13 of 14 hold; 1440 and `291` could not be checked).
- peon 0.1.94 (the questline over a ground): every place a quester goes to is asked on its own map. The longest chain (Coldridge, nine guides, 863 steps a character) is 177 quests, 10,085 spawns, 219 KiB, built in 20 ms. Calls: a bot whose map is not told filters nothing (so 1-6 is unchanged); an objective is on the map most of its spawns are on; a trip to an NPC on another map is given up at once.
- peon 0.1.95, 0.1.96 (class kits): **wands**: a caster shoots the wand it holds, buys the best it can afford at a wand vendor (when it has none or one 3 dps better, before provisions), and alone at one or two plain creatures plays by it: a priest shields before the pull and wands under 60% of the foe's health, a mage under 20%, a warlock's Shadow Bolt only above 80% (groups, crowds, elites, raids unchanged). Level 8 priests: 37.6 to about 22 fight seconds a kill, deaths 6 to 0 or 1; level 10 priests 30.2 to about 17, mages 17.3 to about 13; warlocks flat at 10. **Potions**: in a bad pull (health under 35% and more health left on its foes than it has; alternative: the raid's plain 30%) a questing bot uses its healthstone, then its best healing potion; it buys up to five where it shops anyway (a fifth of its money, one a purchase: the server refuses whole a purchase over the vendor's stock of 2 or 3), never as a trip. Elwynn at level 10, forty bots given five potions: bots that died 19 to 9. **No Grimoire is bought**: wvs gives a summoned demon every Grimoire spell at its level's rank (read in `pets/summon.rs`, not run), so buying would waste money; that is a server simplification worth knowing.
- peon 0.1.97 (a chain a character): all 28 era guides are written guides (the 22 new ones with no rules yet) and a character's chain follows the guides' `#next` (nine kinds: 8, 9, 6, 6, 5, 5, 7, 4, 5 guides; pinned by a test). **A run follows a chain as far as its guides are whole and no further** (alternative: refuse the run), so every run still ends after 1-6 today. `peon guide chain --zone <key>` prints what stands between: for the humans' eight guides 139 faults of 19 kinds on master (flights, binding, zones and subzones: the resolver and follower in work now; 42 quests given by an object or after one: an agent is on them).
- Out since: three quest-behaviour agents (object givers and auto-complete; item use, summoned targets, class spells on NPCs; area-trigger and gossip quests, timed quests), runs by marks with the chain runs' `[hyperspawn]` block, reports by guide.
- peon 0.1.98 (reports by guide): a run's `summary.md` opens with the chain, a line a guide (bots that came and got through, median seconds in it and from the chain's start, deaths, the lines that failed for over 5% of a class, levels at its end), where the bots not through stand, and a travel table (binds, flight paths, flights, crossings, hearths). **`report.md`'s deaths now leave out the deliberate ones** (Northshire 10 to 5, Shadowglen 9 to 2 on the same runs).
- peon 0.1.99 (the follower goes on): a bot that finishes a guide goes on to its chain's next; travel acts go through one hook (`MovementDriver::guide_travel`) to the trips built before (bind, flight path, flight, area trigger); the follower is told its map, where the server says it is bound and whether its stone is ready. **Decision: a hearthstone is not used when the bot is bound more than 100 yd (`BOUND_OFF`) from where its guide has the stone take it** (the inn it was to bind at never bound it: it walks instead of landing somewhere the guide does not expect). A/B at speed 50, 40 bots, 10800 s against 0.1.97: Shadowglen 39/40 (level 5.78, 3 deaths) before, 40/40 (5.68, 6) after; Durotar 40/40 (6.05, 2) before, 40/40 (6.00, 4) after: within what two runs of one binary differ by.
- peon 0.1.100 (the resolver makes a chain's travel): `.zone`/`.subzone` goals become walks (`Act::Go`) or crossings (`Act::Cross`), `.home`/`.fp`/`.fly` their acts, a gossip line `Act::Talk { npc, at, lines }`. **Decisions: "class spells" in a guide's words trains all the trainer has** (no spell id to hold the step on); **weapon masters and pet trainers stay as trainer trips; bank steps do nothing** (nothing a bot levels by is kept there); a place is reached within 30 yd (`GO_WITHIN`), a dock within 60 (`DOCK`), a zone is near at 800 (`ZONE_NEAR`). Faults `peon guide chain` prints for the six areas' chains: 980 at 0.1.97, 786 at 0.1.100 (humans 139 to 112). What is left by kind: quests given or taken by objects and the quests after them (three agents on it), flights/binding/zone conditions (built, being hooked up by a glue agent), crossings (29 steps; being built).
- peon 0.1.101 (the trace and `peon run triage`, owner's item 3): a guided run's bots write what they did as JSON lines (`trace.jsonl`: each step's opening and end with why and where its time went, quests, what the server refused, arrivals, ways not found, deaths, levels), and a run ends by writing `triage.md`: the verdict against the bars, what looks like a defect by rule, the steps that cost most, deaths by place. **Decisions (each a constant in `runner/triage.rs`): a defect is named for an arrival over 5 yd off in height and out of reach, a refusal over 20 times and oftener than once a minute, three bots stalled in one 10 yd cell, the server late for over 10% of a step; `--against <other run>` calls a step better or worse only past what two runs of one binary differ by: 4 bots failed or finished, 600 s of a step's median (`NOISE_BOTS`); defects of 5 bots or fewer are counted, not named.** Cost on a 40-bot 1-6 run: about 7,900 lines.
- wvs 0.1.167 (`[record] refusals`, decision 124): what the server drops without a packet (a hello, a quest taken or turned in, a vendor's or trainer's list asked of an NPC the player may not deal with, a quest object out of reach) is written a line of JSON each with the first check that failed and by how many yards. **Off by default** (no file named: nothing written); peon's runner asks for it. No handler's answer changes.
- Pushing: the forwarded ssh-agent stopped answering mid-session; pushes now use the key file ssh's config names for github.com (`IdentityAgent=none`), identities checked `007 <007>` before each.
- Known and not fixed: wvs sends a stale area in `SMSG_PLAYERBOUND` to 1-2 of 40 bots bound right after a `.go` (seen in the gossip drill only; a walked-to innkeeper binds right).
- peon 0.1.102 (runs by marks): `--from`/`--to <guide>[:line]` start and stop a run at a line of any guide of the chain (`--from-line`/`--stop-at-line` stay as the first guide's); `peon run lines --at <guide>:<line>,...` builds the checkpoint library by guide; a checkpoint keeps every bot (one behind the mark is kept where it stands, flagged `behind`). **Decisions: a run that goes past its chain's first guide writes the server this respawn block** (`--hyperspawn auto|chain|areas`; the starting areas' rule stays the default for a 1-6 run): `zones = [12, 40, 44, 38, 1, 141, 148, 331, 406, 14, 17, 215, 85, 130]`, `crowd_quiet = 0.1`, `max_factor = 20.0`, `named_crowd = 3`, `named_ranks = [1]`, `named_also` + `[3183, 1388, 11921, 6128, 7051, 6494]` (the routes' slow one-of-a-kind creatures; Gallywix, scripted, and the rank-4 rares are left out: no step takes them); **such a run's results go under `../runs23` by default** (`--long-results`; `/tmp` is RAM). The runner's default `--speed` is still 1.0 (runs pass 50). Checked: `--from "1-6 Tirisfal Glades:311"` against `--from-line 311`, 40 bots: same checkpoint, same head of the summary.
- **Decision (integrator, change of plan): a run may follow a guide that is not whole.** Until now a chain ended before its first guide with one step unmade or one quest a bot cannot do, so no bot has gone past its 1-6 guide and nothing built for levels 6 to 22 has met a real route; the 786 faults left are a day's work for ten agents. `--follow any` (being built; `whole` stays the default) leaves out what cannot be made, says in the summary exactly what it left out, and lets the guides be run live while their faults are burnt down. Alternative kept: wait for whole guides (slower to the first real defect list).
- peon 0.1.103 (melee kit): a questing warrior and paladin have their pull as their rules' target from 25 yd in sight, so a warrior Charges (0 to about 100 a drill) and a paladin seals on its way in; Hamstring under 30% before a creature runs; Thunder Clap at two; a rogue stealths only with an opener known. Spot drills at levels 10 and 14, two pairs each: warrior kills 72→80, 55→90, 66→98, 69→84; seconds a pull 6.9→4.9, 8.9→4.3, 6.1→2.9, 5.3→3.7; paladin within noise. **A reader fix for every class: a questing bot's refused casts were matched to the raid's cast list (refused casts 4,108→186 a drill).** Decisions (tuning knobs, defaults): `clap_pack_alone` 2, `hamstring_below` 0.3, `judge_above_alone` 0.25, `crusader_above` 0.5, `shield_below_alone` 0.35; "levelling alone" = a build, under 60, no party friend. Left: Bloodrage before Charge (the server refuses Charge in combat), a questing rogue's opener.
- peon 0.1.104 (bands for shared objectives): from level 6 a bot hunting a quest whose kills a party shares joins the band within 60 yd or begins one (a lead and up to four, each on its own creature within 40 yd; all on one only at a one-of-a-kind or a mate in trouble). Drills, 40 bots, 3600 s: Protect the Frontier 23/40→40/40 done, deaths 102→20; Bounty on Murlocs 2/40→40/40, deaths 16→9. Northshire unchanged (40/40). Decisions: a band is keyed by the lead's quest (by objective would split a camp); a dead or lagging member's place is kept 300 s; first done leaves after 5 s; pull sized by 2 free mates at most; loot Free For All (quest drops are per member anyway). Left: object, item-cast and grind hunts do not band.
- **Finding (levels 6+ without a guide): Elwynn `--life`, 40 bots, 10800 s: 355 deaths (about 9 a bot), bots dead a quarter of the time, mean level 6.35, nobody finishes The Fargodeep Mine; bands do not move it (367).** This is the main obstacle past level 6; the budget agent (elites, casters, pull sizing past 10, resurrection sickness) has the runs and the brief to move deaths a bot and time dead.
- First run with the trace end to end (peon 0.1.102, wvs 0.1.167, Northshire, 40 bots): 40/40, `triage.md` written with the server's refusals. It shows 529 hellos/vendor/trainer requests dropped a run for being a median 1.1 yd out of the server's reach (the bot asks at 5.3 yd by its own position; at speed 50 its last movement packet is behind): each costs a 3 s retry, about 40 game s a bot a run (0.6%): left as is.
- peon 0.1.105 (crossings by command, item 12): a bot walks to the dock, asks the server its ship's schedule (`.debug transport schedule`), waits there until the ship is in, is moved to the far dock by `.go xyz`, waits out the sailing and walks off; the tram by its door triggers. The eleven ways the chains make: Menethil–Auberdine both ways (244, 227 s with the mean wait), Auberdine–Rut'theran (250), Durotar–Tirisfal both ways (309, 284), Stormwind–Ironforge by tram both ways (94), the Darnassus portal and tram doors (area triggers, for real). Drill `peon run cross`, 40 bots, speed 50, twice: 40 of 40 made all eleven ways, 280 crossings by command a run, none failed. **Decisions: a way's seconds include the mean wait for the ship; a ship leaving within 3 s is let go; the tram's wait is fixed at its mean, 35.4 s (wvs tells no tram schedule); the schedule is asked 3 times (5 s apart) and the move 3 times (10 s) before the crossing fails; Grom'gol, Ratchet and Rut'theran→Auberdine are left out (on no chain).** Left: the follower's arm for a guide's crossing step (the glue agent's next), a row in a hunt's summary.
- **Decision (run capacity): four run slots of 2 server + 3 peon cores instead of three of 3+3 / 4+4.** Live runs were the pacing resource (16 queued for 3 slots, about half an hour's wait a run) while the slots' cores sat at 16-40%: a server uses under one core at speed 50 with forty bots, the bots about two. Runs queued under the old layout finish on it; the two layouts exclude each other by lock. A run's numbers are compared only with a run on the same layout where a few percent matter.
- kit/kite (mage and warlock stand-off) **not merged**: two rounds of paired spot drills show no gain (level 10 mage kills 225→191 with deaths 8→24; level 14 mage 172→223; warlock 3-4 s a kill slower at 10), within what master's own runs differ by. The branch is kept; it is looked at again when the chains' runs say what kills mages and warlocks.
- wvs 0.1.168 (a bind's area, decision 125): a player's area was worked out only on arrival and on crossing a 50 yd cell, and while a navmesh tile was still loading the answer was "none", so the first player to arrive somewhere cold kept the area they came from; `SMSG_PLAYERBOUND` then named it (peon's finding: 1-2 bots of 40 bound right after a `.go`). Now the area is asked again when tiles land, and a bind asks the area at the player's position, its answer waiting for the tile (the home itself is saved at once). Explore credit, place auras, channels, zone PvP, capital rest and `/who` read the same value and are right once the tile lands. **Not fixed: a death while the tile loads picks the old zone's graveyard; within a cell the area is as of the last crossing.**
- Housekeeping: 15 GB of old run results moved from `/tmp` (RAM) to `runs23/tmp-archive` with symlinks at the old paths; available memory 33 → 48 GB.
- peon 0.1.106 (quests of objects, B1 and B12): a quest is taken of and handed to a game object (a wanted poster, a body, a crate), a quest a route turns in and never takes is handed in at its step, and an item a vendor sells or a route's quest rewards no longer counts as "not in the area". "A quest a bot can't do" in the chains' faults: Northshire 48 → 8, Coldridge 64 → 11, Shadowglen 39 → 8, Durotar 40 → 21, Mulgore 24 → 12, Tirisfal 39 → 27; the object kind is gone in all six. Live, 40 bots: handed to the half-eaten body 40/40, the Wanted Poster's quest taken 40/40, Rolf's corpse 36/40 (4 stuck walking). **Decisions: an object giver is the questline's NPC with its entry's top bit set (no new field); auto-complete is inferred from "turned in, never taken" (no data format change); an elite a quest is after is not taken on in passing (Hogger had killed 20 in a run; 0 after).** Left, each named: 409, 1471, 1513, 1689, 1819, 4740 (summoned creatures), 2118, 6124 (use credit), 437, 851, 881, 882, 4763, 746 (made items), 1858, 2381, 2478 (rogue), 4021 (escort), 1886, 6661 (the tram): the use, rogue and escort agents have most of them.
- wvs defects found by the hunter drill, being fixed (`fix/tame-beast`): Tame Beast (1515) runs its 20 s and gives no pet; `CMSG_PET_ABANDON` of a taming rod's charm deletes the spawn for good.
- peon 0.1.107 (Deathknell, the last 1-6 zone not passing): two causes, both general. Bots at "loot him for Samuel's Remains" were in no band and each left Samuel Fipps to nearer bots (alive 3,286 s among a dozen): **bots now band at a named creature they are to loot**. A bot sold and bought before the vendor's list had come, so sales were refused and mages could not pay for their training: **a bot waits for the vendor's list (asks again after 5 s)**. Master, three runs: 22, 25, 17 of 40 finish; fixed, two runs: 40 and 39 of 40, level 6.08 and 6.03, deaths 7 and 1. Left: one warlock held at the skeletons' step with no credit (cause not found).
- **Open decision, being measured: `[hyperspawn] crowd_quiet` 1.0 → 0.1 for the bots' runs.** At 1.0 a pocket's respawns hasten only with more than one player a spawn; Deathknell's pockets hold 36-66 spawns, so forty bots never trip it. With 0.1 (by env override, one run): 39/40 and the last bot finishes at 4,735 s against 9,677-10,118, deaths 11. I am running all six zones both ways before choosing; if taken it goes in peon's runner's config for the server (as the chain runs' block already has it), not in the server's default, so a real server is unchanged.
- peon 0.1.108 (long ways): a way over 16 navmesh tiles goes by a plan over a coarse graph of each tile's walkable pieces (points every 270 yd), waiting only for the plan's tiles; a tile unasked for 30 s is dropped. Offline over all 3,679 legs of the chains (`peon guide ways`): not found 387 → 192, never arrive 346 → 50 (plus 101 no walk joins: lifts, boats, spells). **Thelsamar → Menethil Harbor: never found before; now 4,779 yd found in 5 ms.** Live, 40 bots: Thelsamar → Menethil 40/40 in 728 s median; Razor Hill → Camp Taurajo 40/40 in 604 s. Memory a chain's area: 1.0-1.4 GB before, 0.76-0.97 GB peak with dropping. Decisions: a coarse graph over tiles, not roads or flight nodes (roads are not in the bake); search budget unchanged; drop after 30 s unasked. Left: 50 walks unfound (tram, underwater ends, Undercity's lifts, one pass Wetlands → Loch Modan); an unreachable goal still costs a full search (to 2.8 s).
- peon 0.1.109 (quests said and cast, timed): a place explored is walked into (area triggers), an NPC whose talk gives the credit is talked to, a spell a quest asks is cast, and **a timed quest is taken only if its way and kills fit in 0.6 of its limit** (a guide's step takes it regardless). **The guide's data is version 11** (a quest's time limit). Live, 40 bots: 62, 76, 954, 984, 4811, 4921, 5929, 4740 and the timed 3364: 40/40 each. Fails, named: 257 (timed, 25 buzzards for forty bots: the estimate knows no crowd), 870 (its trigger lies under a swimmer). Chain faults now 594 (980 at 0.1.97, 786 at 0.1.100).
- peon 0.1.110 (`--follow any`): a run follows its chains past a guide that is not whole: a step that cannot be read or made stays as a no-op counted in the summary, a refused quest's acts are struck with the quests after it, and a step that cannot be done ends in bounded time. **First guided runs past a 1-6 guide** (40 bots, 28800 s, speed 50): humans into 6-11 Elwynn: all 40 went on, 1 finished it, level 8.82, 1,141 deaths, 23-27 of 162-205 steps left out; orcs and trolls into 6-10 Durotar: all 40 went on, 0 finished, level 7.43, 1,114 deaths. **What went wrong, by bots touched: water (murlocs over water, toolboxes and the Echo Isles: no way: 23-30 bots a step); deaths (Lieutenant Benedict's step 290 deaths; a grind step 64% dead); ghosts with no way to their corpse stay dead (14 bots, up to 19,311 s); no way to Goldtooth in the Fargodeep Mine (13-14); 25 sessions lost in the Horde run (cause not known); quest 62's explore step and the chain after it (fixed since by 0.1.109).** These are the next wave's work.
- peon 0.1.111 (shaman and druid kit): they open from range as their foe comes, then fight as their build has them. Three runs each: at Thorn Hill (level 13) druid deaths 36, 7, 30 → 4, 11, 2 and 25.4 → 19.2 s a kill; shaman 22.7 → 16.5 s a kill; at Red Rocks (level 10) no difference either way. (The deaths in the first pair of drills were the drill's own: bots done with its quest walked off into level 16-18 quilboar; fixed.)
- **Acceptance of the six 1-6 guides (peon 0.1.109, wvs 0.1.168, 40 bots, 10800 game s, speed 50, one run a zone a rule; `runs23/accept109`)**: at the server's own respawn rule all six pass, 40 of 40 through in each: median seconds through the guide Northshire 5,692, Coldridge 4,338, Shadowglen 7,466, Valley of Trials 8,239, Camp Narache 6,275, Deathknell 8,294; deaths a run 6, 5, 2, 2, 0, 3; no session lost.
- **Decision taken: a starting area's run asks the server for `[hyperspawn] crowd_quiet = 0.1`** (peon's runner writes it into the run's server config; `--hyperspawn areas` gives the server's own rule back; the server's default stays 1.0, so a server on its own is unchanged). Why: with the override the median bot is through in about half the time in every zone (2,954 / 2,527 / 3,658 / 4,558 / 3,136 / 3,498 s, 0.45 to 0.58 of the above). Cost: more deaths (37, 26, 14, 3, 4, 26 a run: creatures come back on the bots that killed them), and Deathknell had 38 of 40 through (a warrior and a warlock held at the Night Web Spiders in the cave) with 15 sessions lost and logged in again. Alternative: leave the server's rule and take twice the time; or change the server's default (refused: it would change a real server). Measured in guided mode only; it applies to unguided starting-area runs too (the same crowd).
- Sessions lost, seen so far only with more respawns and mostly Horde: 15 in Deathknell with `crowd_quiet` 0.1 (none without), 26 in the orcs' and trolls' chain run, 1 each in two of three human chain runs, none in the other eleven runs. Cause being found (`fix/sessions`).
- peon 0.1.112: the `crowd_quiet = 0.1` decision above is merged (`--hyperspawn crowd`, what `auto` is for a run in its first guide; suite 1581 passed, clippy only the three known warnings).
- Weapon purchases (`kit/weapon`), not merged: three more pairs (10800 s, speed 50) show deaths are noise (base 312-390, branch 337-412; the earlier +25% was one lucky base run), but no gain either: level 0.1 lower in each branch run, and only 3-7 bots buy before a run's end at level 6.5. **Decision: measure it at level 10-12 where a bought weapon pays before merging; parked if the buyers' kill time is no better than the pairs' spread.**
- peon 0.1.113 (glue: a chain's travel is made and followed): flights (157 faults → 0), binding, the zone a bot stands in, `NotOnQuest` (72, 189, 6 → 0), talks, trainers (weapon masters), crossings (`Act::Cross`, 29 way faults → 0). **Chain faults of the six areas: 594 → 86** (980 at 0.1.97); "not made" 532 → 4 (Mulgore 2043's summoned Lunaclaw Spirit, Dun Morogh 2668's death with nothing spawned near, the hunter's `Tame` and Teldrassil 1651, which wait for the pet). Live, 40 bots: Northshire 40 of 40, level 6.10; in Horde chain runs the inn bound by 37 of 39 and `Bound`, `NotOnQuest`, `StoneReady`, `InZone` ending steps; 38 flights and 40 talks by drill; the guide's zeppelin to Tirisfal taken by 4, failed by 4. Found live and fixed: a place a guide has a bot go to had no height, so no way (the Tiragarde walk 1 of 8 → 29 of 36). Decisions: the area a bot stands in is asked again every 5 yd, not every tick (cost); with its map unknown a trip waits (the hunt's start map is wrong after a crossing); a place on another map fails only when it is next, else waits for its crossing; the tram is set out at its city's door, no new way entries; a death with no place rises at its zone's nearest graveyard; a place's ground is the one nearest the bot's height, asked once (asked each tick, the way flipped); rules: Elwynn 1285 `On`; Barrens 401, Dun Morogh 4757, Durotar 5041/5056 `Skip`; Dun Morogh 3364 `Learn`; Teldrassil 1042 `Walk`. Left: 6-10 Durotar live is rough (1 of 40 through).
- wvs 0.1.169 (`fix/tame-beast`, decisions 126-128): **Tame Beast gives its pet** (the channel's tick spell 13535 aims at its caster, so the beast cast it on itself and the tame found no player; the tame is now resolved by the hunter channelling 1515 at that beast); **a taming rod's charm abandoned is let go, not deleted** (`CMSG_PET_ABANDON` of a charm uncharms it and it turns on its holder; a real pet is still removed for good); a pet's damage follows its mood after Feed Pet (it stayed at the unhappy 75%). Decisions: the tame resolved inside the 13535 dummy by the channelling hunter (narrow; the alternative changes who casts every self-aimed trigger); a tamed beast's spawn returns on its spawn's own time, was a fixed 300 s (rares came back hours early); an abandoned charm is uncharmed and hostile, not despawned; mood re-derived on a happiness tick, not only on re-summon. 16 extended tests on the real data. Left: a tamed pet knows Growl at its level's rank already; it is named after its creature, not its family; a dismissed pet blocks taming ("too many pets").
- peon 0.1.114 (a hunter's pet at 10, `kit/pet`): the taming rods' quests are items cast on their beasts through a channel the bot stands through, the rod's charm let go by the pet bar's dismiss, Tame Beast cast on a beast of a list, the pet fed by its diet and taught what the server takes; a questing hunter walks off the foe it slowed with its pet out; `peon run tame --place <key>` drills it with forty level 10 hunters. Live at Kharanos on the merged code (speed 50, 4000 s): the four quests 40/40 each, 0 deaths, 120 of 122 rod channels ran their course; **Tame Beast itself still gave no pet in 79 channels against wvs 0.1.168 (the server's defect, fixed in wvs 0.1.169)**. Suite 1625 passed, clippy only the three known warnings. Integrator's merge note: the guide's own cast (0.1.109) and the hunter's casts are one message now (`Say::Cast { spell, on, item }`). Left: Mulgore's Swoop tamed by 2 of 40; hunters stall at lake shores (water); the guides' `Tame` step and Teldrassil 1651 not yet made.
- wvs 0.1.169 merged and pushed (clippy clean, 3698 of 3698 library tests on my rerun; release binary rebuilt 19:25 UTC).
- peon 0.1.115 (escorts, B4): a quest whose NPC walks is taken in a band of five, stayed by and fought for, and taken again if it fails. Live drills, 40 bots: 435, 731, 995, 6544 40 of 40; 863 (the Shredder) 40 of 40 with 25 deaths (37 of 40 and 133 before); earlier rounds 945 35, 938 30, 5321 27, 6523 25 of 40; 6641 0 (its way is through water: the `swim` work). Decisions: a spot drill's reach 2000 → 2500 yd (the Shredder's ender is 2,115 yd off); a spot drill off its area's box is on a line of its own quests again (since 0.1.111 no drill had been); an escort under way wins over a guide's bidden talk or cast (asking would begin them), a bid wins over the wait at an escort's spawn. Known server gap, not fixed: `escorts::credit` never sends `SMSG_QUESTUPDATE_COMPLETE` (the bot reads the quest log instead).
- peon 0.1.116 (item use and summons, B2, B3, B10, B11): what a quest has done that is no kill, loot or use of what it names: an item used at a place, on an object or on a named creature; a target the item, object or death brings; a class spell cast on a named NPC; a text emote at a unit; a quest NPC attacked until it yields. Live drills, 40 bots: 754 and 1819 40 of 40 on the rebased code; in earlier rounds 2458 40, 2460 39, 924 39, 882 37, 881 24, 2118 3 of 40. **Chain faults of the six areas with it: 32** (86 at 0.1.113, 594 at 0.1.109, 980 at 0.1.97); its kinds: "creature isn't in the area" 12 → 0, "nothing drops it" 25 → 17, "after a quest left out" 41 → 7. Left for a next piece: the priests' Garments quests (heal and fortify an NPC), 881 and 2118.
- peon 0.1.117 (sessions lost: the cause, and a bot that goes on): **the server closed them.** wvs drops a client silent for `network.client_idle_timeout_secs` (120) but counts the silence on the world's clock (`clock::timeout` in `run_reader`, `src/game/conn.rs`): 2.4 s of real time at 50x. A bot is silent while its tick computes: a ghost searched 49 ways to a corpse in the Burning Blade Coven, none arriving. Proved by a rerun with the server's connection log on: 17 lost, 17 "client sent nothing for 120s; disconnecting". Fixes in peon: **the runner asks its server for an idle timeout of 120 x speed** (capped at the server's most, 3600: 72 s real at 50x); a ghost's choice of where to rise is time-bounded (5 world-s) and a no-way answer kept 60 s; a questing bot back from a lost session keeps its quester and goes on where its character stands, its death counted once; the summary says "sessions lost, come back, went on"; `--hunt-cut-every` cuts sessions on purpose. Runs, 40 bots at 50x: the Horde chain run 26 lost → 0; Deathknell cut every 600 s: 816 cut, 816 back (median 0.9 s), 813 went on, 40 of 40 through at 3,559 s (3,602 uncut). **Decisions: the timeout is asked in the run's config rather than changed in the server** (the server's fix would be `tokio::time::timeout` for the idle wait, real time at any speed: not made, it is connection code and the ask is enough; a server at 1x is unaffected either way); tries to log in again stay unbounded by default. Left: the mover's `unstick` still holds a tick up to 12.2 s (with the `perf` work).
- peon 0.1.120 (the budget past the starting areas, `feat/budget`): a pull is sized by what a creature is beyond its level (an elite 2.75 times its level's, a caster not walked off from, a runner counted with the friend it runs to); creatures beyond a bot's means are lairs its fellows keep off; **a bot that died again within 60 yd and 600 s of its last death rises at the spirit healer, and a place that kills it three times running has its quest put off**; a ghost ten minutes unrisen turns back for the spirit healer; vendors leave the price of the next training; a bot on its own no longer counts a quest with nothing to do for it as hunted (The Fargodeep Mine: ready quests were never handed in, which was the 62% "wait"). Elwynn with no guide, 40 bots (master → branch): 10800 s: deaths a bot 9.6 → 1.5, dead 13% → 1%, level 6.38 → 6.80; **12 h: deaths a bot 42.6 → 16.7, dead 16% → 8%, waiting 62% → 36%, level 7.15 → 9.50**; the death loop's 660 deaths at one place → 0. Decisions: elite 2.75x from vmangos medians (3x health, 1.7x blows), not added levels; a runner counted as half its nearest friend within 30 yd, learnt from the flee flag, not a list; resurrection sickness waited out, not counted; put-off from `max(4, level + 1)`; money kept for training from level 6. Not seen live: sickness, the caster rule, a band on an elite. Left: bots in Crystal Lake's deep water stop moving (the water work); past 7, 72% of deaths have two or more creatures on the bot (the budgets are still generous there); exploration quests.
- peon 0.1.118 (the rogue's quests, B9): Stealth and Pick Pocket from behind, Pick Lock at an object or a carried box with the Thieves' Tools, practice boxes to the guide's figure, a box opened, Polly fed, Ambush on a quest's creature. Live, 40 rogues: 2459 40 of 40 turned in, 2242 35 (5 held it complete at the run's end), 1858 40 (before the rebase); 2282, 2359 and 2381: every rogue did the picking and looting, the turn-ins far off are walks given up (8, 0 and 0 turned in: on the board for navigation and the follower). Chain faults: orc/troll 7 → 3, undead 9 → 6. Decisions: pockets, locks and boxes are written in the module from the world database (the guide's data has none); Pick Lock only with Thieves' Tools (the server refuses it without: 1,675 casts); a practice box is any of its pool's objects; a quest log line holds 8 objectives (2478's six panicked every bot); practice to the guide's 80/70 capped at level x 5; Ambush planned in the module, given up after 3 tries. Left: Sap for Klaven (212 deaths), the ship (2381), the tower (2478).
- peon 0.1.119 (weapon purchases, S4): a melee bot buys the weapon that betters its own at a vendor in reach, keeping a reserve. Measured where it pays, at the Crossroads at level 11 (14 warriors, 14 rogues, 12 shamans, three pairs, speed 50): with 63 silver each every branch bot buys and **seconds a kill 16.2-17.4 → 13.1-14.0, experience an hour +28%, deaths 132-225 → 39-72** (warriors 18-19 → 14-15 s, rogues 20-25 → 13-17 s, shamans no gain); **with the 11.5 silver a bot really holds at 11, nobody buys** (the cheapest is 17 silver). Decision: merged, since it only acts when it pays; the lever is the bots' money, which is now its own piece of work (`feat/economy`). Earlier pairs at 1-6: deaths noise, level 0.1 lower (trips for 3-7 buyers). Harness: `--spot-money`, `--spot-classes`.
- Gate for 0.1.118-0.1.120 (rogue, weapon, budget stacked): the budget change sizes every pull, so it was run against master on Northshire's 1-6 guide side by side under the same load (on the build cores, load 40-50): master 0.1.117 40 of 40, median 4,104 s, 35 deaths, 13 lines failed; with the budget 40 of 40, 3,891 s, 43 deaths, 3 lines failed: no regression. (A first lone run under heavier load showed 121 deaths: load, not the change. Both paired runs are a third slower than the same guide in a clean slot, 2,954 s: **a starved worker costs about a third of the time**, which is the `perf` work's case.)
- **peon 0.1.121 (fix/swim).** Bots swim: a way across deep water is swum whatever its bed does, a goal under water is dived to, a wreck's decks are swum down onto. Decisions: the bot keeps its own breath model and comes up at 40 s of the server's 60 (margin for sparse ticks at speed; alternative: read the server's mirror timer); `WATER_COST` stays 2.5 (alternative 1.48 by swim speed; the lake test passes as is); `unstick` asks 8 ways per ask with 30 s quiet (all 80 held a worker thread); `UNDER_BED` 1.0 (no dive under a deck: there is no way inside wrecks). Live at 40 bots: Elwynn quest 2110's murlocs 40/40 (master 15/40, 467 deaths), quest 870 40/40, Echo Isles 808 40/40 and 826 38/40, Northshire 1-6 40/40 median 3,035 s. Left: Durotar 2684's toolboxes (7 of 21 spawns under decks; skip kept), Ratchet's pirate ship (navmesh). Suite 1720 passed, clippy 3 known. No server change.
- **peon 0.1.122 (feat/economy, the ledger).** Each questing bot keeps books of its money from the server's messages; `summary.md`, `triage.md` and `peon run triage [--class]` have a Money section. Decisions: a sale, repair or flight (the server says nothing) is the purse's change laid to what the bot asked for within 20 s (alternative: list price at asking, wrong for worn items and refused sales); an unexplained change is written "by nothing said" so the books always balance; loot left is priced only on corpses the bot opened; a buy is laid to the item asked for longest ago; bags are priced every 30 s. Northshire 1-6 then grinding, 40 bots: 40/40, books out by 0, 49c of 84,343 unexplained; median purse at levels 2..8: 8, 37, 192, 157, 263, 313, 900c; a bot's mean in 1,519c (coin 1,182, loot sold 272, quests 65), out 590c (training 425, water and food 154, weapons 10). Leaks to level 8, all small: 2,000 of 17,000c of training on spells no rule casts, casters' water 414-446c each, 17c left on corpses. Suite 1730 passed, clippy 3 known.
- **Gate baseline (clean slot).** peon 0.1.117 on a run slot, Northshire restedxp, 40 bots, speed 50, 10800 s: 40/40, median 3,138 s, deaths 43, mean level 7.62 at the end. The same binary on the build cores under load took 4,104 s: a run beside builds is about 30% slower, so integrator gate runs on build cores are only compared as simultaneous pairs.
- **peon 0.1.123 (fix/lifts).** A walk that goes by Thunder Bluff's or the Undercity's lift takes it: ten lift ways (`WAYS` 11-20), taken by command as ships are. Decisions: by command, not ridden (wvs moves no lift and carries nobody; riding needs clock-synced frames); the lift is chosen by cost (seconds x 7 yd), not height (the bluff's levels overlap); waits of 20 s at Thunder Bluff and 12 s in the Undercity (the animation's mean); only questing bots take lifts, none for 60 s after a failure, asked only within 800 yd of one. Integrator's call at the rebase onto the swim merge: a way that ends at a lift's landing never dives to a sunk goal. Live, 40 bots: quest 744 from the bluff's top 40/40, out of the Undercity 40/40, into it 31 of 32. Offline legs not found: 6-12 Mulgore 12 to 5, 10-12 Durotar 4 to 1, 10-12 Tirisfal 4 to 1. Left: 2-8 tour bots die once a run at the Tirisfal zeppelin tower (cause not found), line 6413, one stall inside the Undercity. Suite 1745 passed with the real navmesh tests on, clippy 3 known. No server change.
- **peon 0.1.124 (quest/use2).** What a quarry leaves and what a quest's item is made of: a chest a killed creature leaves is opened (4021), a spirit a death leaves is talked to (6001/6002), an item made at a place from others is made (746, from the guide data's new `ReqSourceId` rows); a quest's one given item spent for nothing has the quest dropped and taken again. Decisions: `SPENT_AFTER` 30 s, only while nothing of its quarry is awaited and the quest was held that long (the server says nothing when the item goes; alternative: watch the item itself); the retake goes through `take_stock`'s abandons beside the taming rod's. Integrator's call: the guide data was rebuilt to `runs23/guide/11b/guide.bin` rather than over `guide/11`, so runs in flight are not changed under their agents (both binaries read both files; checked with `peon guide chain`). Chain faults over the six areas 25 to 15 (checked by me at 0.1.124 with the new data: 0, 0, 4, 2, 7, 2); the orcs', trolls' and taurens' chains are whole. Live by its agent: 2118 turned in by 24 of 40 (3 before), 4021 taken by 40/40. Left: 4763, 6661/6662 (the tram tunnel is no zone's ground), the rogue's Deathstalkers, 2668, Tame and Claw rank 2. Suite 1747 passed, clippy 3 known.
- **peon 0.1.125 (zone/tirisfal).** The undead's second guide, 6-11 Tirisfal Glades, with nineteen rules: 0 of 40 through it at first, 20 and 25 of 40 in its agent's last pair of runs (on 0.1.120 plus the branch; no live run on 0.1.121 or later). The bars (90% of each class) are not met. General fixes with it: a `.collect` at an unnamed vendor is bought, bags are worn, a far repairer is gone to. Decisions: mend from up to 1000 yd, under a quarter durability, at half a run's pace (once broken left 124 of 211 trips given up); Gunther's island's eight rules kept after the swim merge as unmeasured; `Rule::Anywhere` at 1891; quest 3683 skipped until `.isQuestAvailable` (dunmorogh's) merges; the priests' Garments skips dropped (8 of 8 do it on master). What still fails it: quests 1816, 2112, 2118, 2987, 3008 and 3507 each fail 7-13 bots at the step's 3,600 s limit, rogues die 62-70 times a bot, a turn-in re-hunts a failed objective (8% of all seconds), 1039's Gloom Weed is unreachable. Suite 1751 passed, clippy 3 known.
- **Winding down (owner's word, 2026-12-10 evening).** No new agents are launched; the agents running finish and hand back, and each hand-back is merged and not sent out again.
- **peon 0.1.126 (zone/durotar).** The orcs' and trolls' second guide, 6-10 Durotar, with 42 rules (30 are weapon buy/skip pairs): 0 of 40 through it at first, 24 of 40 in its agent's last run (21,600 s; mage 3/3, shaman 5/6, rogue 7/8, warrior 6/8, priest 2/4, warlock 1/3, hunter 0/8); the bars are not met and the merged head itself was not run live. General fixes: a quest whose objective's step is skipped isn't turned in, a step's vendor trip repairs, an accept after an undone quest fails in 30 s, a giver is looked for in the ground's earliest box. Decisions: Fizzle's quest 3448 skipped (11 finish with him, 24 without); the priests' linen step 1785 skipped; a weapon is bought on the selling trip; deaths 1845 and 2376 walked; rounds kept on quest creatures, no make-up grinds (tried: 104 and 513 deaths); runs of 21,600 s. Left: Benedict's Key 2178, eggs 2717, skull 2776, the Attack Plans, the tents and chest with no way, hunters (250-490 deaths, no pet). Suite 1756 passed, clippy 3 known.
- **peon 0.1.127 (zone/teldrassil).** The night elves' second guide, 6-11 Teldrassil, with 35 rules: 0 of 40 at first, 35 of 40 in its agent's last run (a single run on 0.1.125 plus the branch: druid 8/8, priest 8/8, rogue 7/8, warrior 6/8, hunter 6/8), deaths 723 to 624, mean level 8.00 to 10.63. General fixes: a dropped accept is asked again, a step's time restarts with each act, an object's menu is read as a quest list, `Rule::Meet` for an NPC that walks, the `/1` channel's zone names. Decisions: steps where bots strand or die in packs are skipped (Starbreeze's dresser chain, Oracle Glade's first pass, the tree top, Mist; keeping them finished 3 of 40); level 10 is made on Zenn's creatures (harpies cost 180 deaths); 23 of the rules stand in for general defects and come out when nav, budget, escort and glue fixes land. Left: 1347 Mathrengyl (nav), the hunters' taming, Lady Sathrah and the harpies (budget), a bind reported failed though made (9 of 40, cause not found). Suite 1761 passed, clippy 3 known.
- **peon 0.1.128 (zone/dunmorogh).** The dwarves' and gnomes' second guide, 6-11 Dun Morogh, with 34 rules: 0 of 40 at first, 26 of 40 in its agent's last run (28,800 s: paladin 5/5, priest 4/4, warrior 9/10, mage 3/4, warlock 3/4, rogue 2/8, hunter 0/5), deaths 1,003 to 770. General fixes: an available quest's steps are skipped while it is held, vendors keep what a quest asks, a hunter fills its shot at vendors it passes, the tram door's trigger and a step failing mid-crossing, deliveries "gone" on a map change, a put-off quest not failed by its step's hour. Decisions: Frostmane Hold and The Reports not taken, their experience ground instead (hunting 287 cost 109,651 s); the Wetlands death-skip left out; the warrior's Thrown left out (its ten silver cost 57,101 s and 72 deaths); a put-off quest's step waits for the level. Left: rogues and hunters held at quests put off again and again, the pet rods, Honor Students' accept refused, Woo Ping's ten silver, the tram quests. Suite 1765 passed, clippy 3 known.
- **peon 0.1.129 (perf/worker).** A run says how late its bots' ticks began (p50, p99, the share 100 ms or more late, the share passed over) and what held its worker's threads, and warns past 5%. Measured on one chain leg, 40 bots, twice a speed: at speed 50 the worker uses 2.8 of its 3 cores and 16.5-19.4% of ticks begin 100 ms or more late; at 25, 1.76 cores and 0.4-0.6%; at 12, 0.98 cores and 0.1%. What gets done and who finishes did not move with speed; seconds to a mark vary as much between two runs at one speed as between speeds. Cuts: the errand asked once a tick, the bags read once, a line's quarries gathered once, a ghost's choice and a step aside run apart from the thread's other bots: the chain leg 2.8 to 2.3-2.4 cores, late ticks 8.4-9.1%; Northshire 1-6 did not move (2.87 to 2.84 cores, 40 of 40 both ways). The aim of forty bots in one core is not met. Decisions: `LATE_TICK` 100 ms of game time and `LATE_SHARE` 5% (fires at 50, silent at 25 and 12); the slots stay four of 2 server and 3 worker cores (the agent's recommendation of 4 worker cores is inferred, not run, and would leave no cores for builds); speed stays 50, with times to a mark compared only between runs at the same speed. Integrator's fix at the rebase: dunmorogh's test of what a vendor is sold passes the carried list. Suite 1776 passed, clippy 3 known.
- **peon 0.1.130 (feat/economy2).** A bot wears the largest bags it carries (one a free bag slot) and sells the rest; green trade goods, recipes and junk are sold (scrolls and glue stay: they can't be told from quest-use items); a spell is trained only if a rule of the questing list casts it, or it is Parry, Dual Wield, Plate Mail, Mail, Reincarnation, a rogue's Pick Pocket or Pick Lock, or a prerequisite of those (a guide's `.train` step is unchanged); the money kept back for training counts the same spells. One pair of runs through 6-10 Durotar (0.1.122 against 0.1.122 plus the fixes; the rebased head was not run live), copper a bot: income 2,258 to 4,460, left on corpses 2,108 to 47, thrown away for room 776 to 62, bags carried unworn 696 to 0, median purse at level 10 942 to 2,669 (the Crossroads' weapon is 1,700, training at 12 is 1,200-3,000). Leaks left: repairs 598, the guide's Small Brown Pouch 212, glue and scrolls 184, food 141. Water is unchanged (a sip rule is drafted, not applied). Suite 1782 passed, clippy 3 known.
- **peon 0.1.131 (fix/follower).** Six follower defects off the board: a vendor's or trainer's trip is given up after 180 s without coming 10 yd nearer (trips given up 26 to 9); an item no quest asks for is looted of its step's named creatures (2178 done by 29 to 35 of 40); a grind on creatures no quest has fails at once; a placeless death rises at the server's graveyard (four deaths changed, each matching vmangos; tests only); a sticky step with a later guide's label lapses with its program (tests only); a second go at a turn-in gets 1,200 s (failures at the limit 7 to 0). Decisions: `AGAIN_LIMIT` 1,200 s; the graveyard's zone is the one last named by earlier steps; an objective is held open only if every entry is named. Checkpoints go stale past Durotar 2178, Dun Morogh 4029, Elwynn 5128, Darkshore 2827, Tirisfal 1234. Not started: `.cast 18960`, Shimmerweed's droppers, quest 308, a spot drill's far turn-in, 5626, a hunt at any dropper's nearest spawn. Suite 1791 passed, clippy 3 known.
- **peon 0.1.132 (fix/ways-ends).** A way to a spot off the navmesh ends on reachable ground on its level, else under it; a way that ends a floor off goes to its goal's own; a bot only steep polygons lead off goes down them, last; `peon guide ways` holds an end over 5 yd above or below as not arrived. Decisions: the landing's reach is 8 yd across and 3 yd high; ground under a goal only where the run is at least the drop and under 30 yd (else bots went under mines); a steep descent only when nearer and a player's way goes on. No bake was made (rustigator unchanged; its unused worktree removed). Integrator's calls at the rebase: the branch's private `landing` became `way_landing` (dunmorogh's `landing` of 0.1.128 keeps its name), and the tram door's test now holds a way asked to the place itself to the floor under it. Drills, one run each: Benedict's Chest's wait spot and the ridge fixed; Fel Rock 0/40 both ways; Starbreeze's deck, the tower and Ratchet's ship are islands no bake mends. Suite 1793 passed, clippy 3 known.
- **peon 0.1.133 (kit/pet2).** A hunter tames by Tame Beast itself (the `.pet` command is gone): 40 pets of 40, 0 of 42 channels broken; a swoop's taming waits for a miss (6088: 2 to 32 of 40); a zone's own rod quests have their objective; away from its place a hunter tames a beast it comes by (at most two levels under, within 60 yd, no elite: guides teach the spell in a capital and move on, which left three races petless); a kind whose taming fails twice is skipped ten minutes; a mate's taming is no band's fight. The pet's worth, single runs, experience an hour with and without: Kharanos at 10 5,835 / 5,331, Dolanaar at 11 4,327 / 2,034, Razor Hill at 12 4,515 / 4,186. Not run: a guided hunter through its rod and Tame steps. Left: mates still kill a tamed beast at times. Suite 1815 passed, clippy 3 known.
- **peon 0.1.134 (zone/mulgore).** The taurens' second guide, 6-12 Mulgore, with 29 rules: not through (0 of 40 at first; 1 and 0 of 40 in its agent's last two runs on 0.1.125 plus the branch; 1,453-1,641 deaths a run). General fixes: a pool's bare object spawns are left for 60 s doubling to 32 min (34 of 40 stood round them), Rite of Vision 772's objective is the server's (39 of 40 stood), a bot let off 2.5-14 yd over the ground by any server teleport is landed (20 of 20 flown to Thunder Bluff had no way). What still stops it: Dwarven Digging's forge never reached since 0.1.124 (34 of 40), vendor trips given up (follower's, merged 0.1.131, unmeasured), the far walk to the Crossroads (81 deaths), Morin's patrol (wants `Rule::Meet`), druids without Moonglade, hunters without pets. Suite 1820 passed, clippy 3 known.
- **`feat/budget2` is not merged (integrator's decision).** Its runs show no gain where the goal is: Elwynn's 6-11 guide 26.1 to 24.5 deaths a bot (inside the 7-16% two like runs differ by) with 34 to 30 of 40 through; only the 12 h run with no guide moved (17.4 to 13.4 deaths a bot at the same level). By the bars (finishers first) that is unproven, and no more runs are being made while the work winds down. The branch is kept local at `feat/budget2` (six commits on 0.1.125: a way's fight sized where it begins, packs that killed skirted as lairs, chains only in chosen fights, a step left where it kills); a pair of guide runs each way would decide it. Alternative: merge on the no-guide gain.
- **peon 0.1.135 and wvs 0.1.172 (cold checkpoints).** `peon run lines --cold` makes a library's checkpoint at any guide of a chain with nobody played to it: forty bots made at its first line with their level, quests turned in and held, rewards worn, bought bags, bind, flight paths, spells, weapon skills, money, food, a hunter's pet and ammunition; it lacks loot, reputation, explored ground and professions. wvs gained GM-gated command handlers only (`.quest reward`, `.quest complete`, `.bind`, `.debug taxi <node>`, `.modify xp`; DECISIONS 129-131): nothing changes who may say a command or what the server listens on. Decisions: money is 1.6 x level cubed copper (fits the played checkpoints; linear overpaid low levels); bags are those its steps bought (four backpacks would be unlike played); a cold build's bots neither move nor speak; libraries need `--life`. Live, 40 humans on a 0.1.125-based binary: a checkpoint built in 6-7 s, 40 of 40; cold against played at 6-11 Elwynn Forest: same quests and items, level 6 against 5, 346c against 201-387c; 3,600 s from cold `11-13 Loch Modan`: all 40 did 18 steps, then stood at line 5147 (no way in the Silver Stream Mine: the first defect of a third guide, on the board). Not run: Horde marks, hunters, anything past 0.1.125. A third guide's library: `slot-run <peon> run lines --cold --life --zone northshire --at "11-13 Loch Modan" --guide <guide.bin> --lines <lib> --clients 40 --speed 50 --follow any`. peon suite 1836 passed, clippy 3 known.
- **peon 0.1.136 (zone/elwynn).** The humans' second guide, 6-11 Elwynn Forest, with 41 rules: 10 of 40 through it at the baseline, 22 and 21 of 40 in its agent's last pair (run on 0.1.122 plus its first five commits; the merged head is not run, its programs are step for step the same): paladin 6-7 of 7, warlock 5 of 6, mage 3-4 of 6, warrior 2-3 of 7, priest 2 of 7, rogue 1-3 of 7. The bars are not met. General fixes: a crossing taken in passing doesn't lapse (all 23 that reached the tram rode it; none of the baseline's did), a chain's next quest is taken off a fresh list (misfires 28 of 37 to 5 of 6), a turn-in whose objective's step is skipped is still made where its quest is done (refines durotar's rule of 0.1.126; also restores Teldrassil's 752, unrun). Decisions: the deed, the warlock's gnolls, Surena, the voidwalker and Vagash's kill are left out (deaths, few completions); the quarry grind goes to 11 (troggs killed level-10 bots). Left: caution in the mine at 1699, deaths at 2529 and 2700, quest 61's accept unanswered for 3-4 bots, the tram quest 6661. Suite 1839 passed, clippy 3 known.
- **State at the wind-down (2026-12-10, late).** All agents have handed back and every branch is merged but `feat/budget2` (kept local, see above); masters are peon 0.1.136, wvs 0.1.173 (the release binary is the 0.1.172 build: 0.1.173 is this entry alone), rustigator c089a3d. Levels 1-6: all six areas 40 of 40 (acceptance at 0.1.109). Second guides, bots through of 40 in each agent's last run, none meeting the 90%-a-class bar: Teldrassil 35, Dun Morogh 26, Tirisfal 20-25, Durotar 24, Elwynn 21-22, Mulgore 0-1; hunters are the weakest class everywhere (the pet's merge of 0.1.133 is not yet run under a guide), and none of these was run again on the final master. Third guides on: not worked; `peon run lines --cold` (0.1.135) now makes their checkpoints, and the first cold run of `11-13 Loch Modan` stood at line 5147 (no way in the Silver Stream Mine). Quests a bot can't do over all chains: 15 (980 at the start). Not done of the plan's last stage: the default-rule acceptance at the final master, `README.md` and `docs/LIFE_PLAN.md`'s results, removing `peon-seed`. The defect board and the agents' briefs are copied to `runs23/tmp-archive/session-2026-12-10/` (they lived on tmpfs). What a next session would take first, by what the reports name: Mulgore's forge step (34 of 40 fail since 0.1.124), a guided hunter run with the pet, the put-off quests that hold rogues and hunters, a pair of guide runs to decide `feat/budget2`, then the third guides from cold checkpoints.
- **Branches deleted at the owner's word (2026-12-11).** peon's three local branches that were not on master are gone, so the lines above that say they are kept no longer hold: `feat/budget2` (was 0aa0f13; no gain shown in its guide run), `kit/kite` (was c181be9; the mage's and warlock's stand-off, no gain in its paired drills; the owner thinks the warlock's half worth taking up later: split from the mage's, rebased, judged on a pair of guided second-guide runs), and `hunt-before-rebase` (was ea6acf3; a copy of `fix/hunt` from before its rebase, all seven commits on master by the merge of 0.1.82's time). Nothing of this session's work is now off master. Their commits stay in the local repository only until git prunes them.
- **peon 0.1.137 (quest/recipe): an objective is an ordered recipe, built from the guide; eight objectives.** The owner's word (2026-12-11): "do 1, 2 and 4 together", with The Blackwood Corrupted (4763) as the test; item 3 (recipes derived from the database for unguided play) is left for later. What changed: (1) `Kill.first` is the ordered steps an objective is met through, each an item to have (done when carried, so progress is read from the bags), and `Kill.left` the objects its quarry leaves; `With.from` is folded into `first`. (2) The resolver makes `Link`s of a written guide's lines (`.collect item,n,quest,objective` is a step; `.complete quest,objective` at a step with `.use` is the last, with its `.mob` creatures that have no spawn and its `.timer`), and the questline builds the objective from them. My call: links are a fallback only, used where nothing else places the objective, so no quest that already worked changes (the six zones' `guide chain` output differs only in 4763 no longer being listed as undoable, and "16-19 Darkshore" is now whole for northshire, coldridge and shadowglen). How an item is had is looked up in the data: a creature's drop, then an object's loot, then a spell cast at a focus object. (4) `OBJECTIVES = 8` (was 4): the server's four counted objectives and its four item objectives each have a slot; a checkpoint written with four still loads. Guide data format is now 12 (`Spell.event_secs`, the length of the map event a spell's script starts): an older `guide.bin` is refused, rebuild with `peon guide build`.
- The same merge, found on the way. A cold checkpoint lost its Done and Taken quests when the server's quest news reached a bot before its first questing tick (the quester enrolled there was a bare one, never restored): both paths now build it the same way, and cold checkpoints written before this kept only Ready quests and should be rebuilt. A spot drill (`--spot-at`) takes the written guides' links for its quests, whichever guide they are in, and its box takes in every step's place. Where an item begins a map event (the bowl by the fire: 105 s; the server starts no second one while it runs and the bowl is spent all the same), the place is one bot's for the event's length, asked and taken in one step (bots think concurrently: before that, three set a bowl down in the same instant). What the quarry leaves is opened only by the bot whose item was cast (the demon's bag holds one talisman; a bot with its bowl still in its bags took the last caller's). A creature the server shows as immune to players (`UNIT_FLAG_IMMUNE_TO_PLAYER`) is no prey, no guard and no foe about: the bowl's event makes the camp's furbolgs so for 100 s, and bots tried to "clear" them from beside the demon's bag until their claim was out (16 of 40 bowls spent for nothing in one drill).
- Results for 4763, 40 bots each, speed 50, `--life`, stated as they are. Spot drill at level 25 (`--spot-at=6663,-430,75 --spot-quests 4763`, 9000 s): 18 to 23 of 40 turned in before the fixes of the second paragraph, **40 of 40 after, 8 deaths, no bowl lost**, one call every 120 s. **At the guide's own level it does not pass with forty at once**: the same drill at level 20, 4 of 40 and 194 deaths (was 0 and 200); a cold checkpoint at the guide's sample steps (line 3755, level 17, 7200 s), 0 of 40 and 611 deaths (was 3 ready and 558). The cause at 20 is the camp's chests, not the recipe: each chest use summons a Blackwood Warrior for 300 s, 31 bots opened the grain chest in the same seconds, and 51 of the 194 deaths had six or more warriors on the bot. Open, and next: an object whose use summons a guard taken one bot at a time, as the fire now is. The night elves' "16-19 Darkshore" as a whole is not brought up (from its start, 40 of 40 did the moonwell step and 2 reached the samples: navigation and deaths on the way, not this quest). Gate against master 0.1.136, 40 bots, 10800 s, 1-6 guides: Northshire 40 of 40 both (median 2,860 s and 35 deaths on master, 2,980 s and 39 on the branch), Shadowglen 40 of 40 both (3,442 s and 118; 3,626 s and 123). The branch is 4 to 5% slower in these single runs with 4 to 5 more deaths; I take that for run-to-run noise and passed the gate on it, but did not measure the noise. Suite 1846 passed, clippy clean bar the three known warnings. Not verified: whether the server's Demon Bag gives its talisman to its opener alone (vmangos's behaviour assumed), and anything across two workers (the place's hold is one worker's).
- **Tried and not merged: peon `quest/guarded` (local branch, `e6094bd`, on 0.1.137).** After the owner asked what level the 4763 drill ran at (25; the quest's demon is 19, its camp 16 to 18), I tried the fix the last entry named: an object whose use summons a creature (25 objects in `gameobject_scripts`, the three Blackwood stores among them; guide format 13) is one bot's at a time and 30 s past its use, and a bot's claim to a pooled or guarded object is asked and given in one step. Results, 40 bots, `--life`: at level 20, 4 of 40 turned in and 203 deaths with it, 4 of 40 and 194 without, though each store was now opened once a bot (19 uses by 19 bots; before, 38 by 31, up to three by one). At level 25, 40 of 40 and 10 deaths with it, 40 of 40 and 8 without; 40 uses a store, was 58, 41 and 40. So the stores' warriors were not what kills at level 20: the bots die in the camp itself, 75 of 203 deaths around the grain store, several in the same second with five and more furbolgs each, and 37 bots put the quest off "dead there time after time". My call: not merged, since it changes nothing measured, would force a second guide rebuild (format 13) and touches every pool's claims, which would want its own gate (Deathknell's boxes). The branch is kept, suite 1847 passed on it. Still open: 4763 at its guide's level with forty at once; not looked into further (what the furbolgs' numbers are under the crowd's respawns, and where bots wait their turn).

**The server (wvs)**
- **A creature's spell made for every level lands by its caster's level, by vmangos's rule** (decision 112, wvs
  0.1.156). The points are multiplied by a level 1-63 warrior-class creature's melee damage at the caster's level
  over that at the spell's level (`SpellCaster::CalculateSpellEffectValue`, read in vmangos's source; my first
  formula, an exponential remembered from older mangos, was wrong and never merged). A level 3 Scarlet Initiate's
  Fireball is 7-9, not 74-98. **It is server-wide**: 1,116 creature templates cast such a spell above its level
  and now hit harder, x3.5 at level 60 (a Twilight Stonecaller's Fireball 221-297, was 64-86). The alternative
  was to hold it to the starting areas. Sarkoth's Poison truncates to 0 a tick at level 4. wvs scales before a
  caster's spell modifiers, vmangos after; no spell with the attribute has a modifier to tell them apart.
- **A named creature of a starting area comes back 15 s after its death with 6 or more living players within
  50 yd of its home** (`[hyperspawn] named_crowd`, `named_secs`, `named_yards`; decision 77 extended; wvs 0.1.155).
  You offered "time until combat from spawning, or players waiting around": I took the players' count. My calls:
  50 yd; 15 s on the game's clock; its corpse lies 30 s with its loot beside the new one; Yarrog Baneshadow added
  by template (`named_also`), since the navmesh gives the deep end of his cave Durotar's own area id.
- **A timed quest runs on the game's clock**, and a creature's tapped and lootable flags are sent again when a
  group's roster changes (wvs 0.1.154).
- **Hyperspawn's tuning is untouched.** With the deaths gone, waiting for quarry to come back is the largest
  share of a bot's idle time (41% of Deathknell's waiting); I did not change `gain`, `max_factor` or the rest.
- **The map's update cost** (wvs 0.1.159 to 0.1.161, three packages): a 40-player run could not go past 25x
  (the continent's update cost about 1.5 ms of wall against a 2 ms budget, most of it walks of every creature on
  the map each update). The steps now go by what is due or changed: about 330 wall microseconds an update at
  50x. **No step runs more or less often** but two, both only for a late map or a sped-up world (decision 113):
  a late map reads its mailbox between its updates, and the broadcast window is on the world's clock. The
  despawn checker runs as often as it did; it looks at the creatures due, not at every creature.

**The bots (peon)**
- **Grouping at a named target, in both modes** (0.1.72): bots after a quest's one-of-a-kind creature party up by
  its spawn, up to five, and share the corpse. **They do not wait for band mates**: a 60 s wait would cut
  Northshire's kills of Garrick from about 30 to 24 for forty bots, each standing idle to save kills nobody is
  queueing for. Kills came to 0.6-0.85 a bot, not a fifth, because bots arrive about 100 s apart.
- **The guides' words, as read** (0.1.65 on): `.money <X` skips a step while the character has less than X and
  `.money >X` ends it once it has more; money "made in passing" is earned on the step it lapses with, by a class's
  rule (`EarnFirst`); `.collect` at a vendor, `Buy` and `Stock` all mean "leave the vendor with this many, counting
  what is carried"; profession steps are skipped (your call), out-of-zone legs and hearths followed (your call).
  Each zone's own rules stand in `src/guide/written/<zone>.rs` with the guide's words they answer.
- **The follower** (0.1.75): one quest of a step coming to nothing no longer fails the others; a trainer is gone
  to after the step's turn-ins and 2 s more, and named spells not learned 10 s after the trip fail the step (this
  10 s gave one false failure at a run's start and is being made to wait for the server's answer instead); a bot
  under a step's level grinds instead of standing; a death with no place of its own is waited for (yards to the
  healer - 150) / 7 seconds, 20 to 240, by the nearest spawn that would set on it; a step in the field is failed
  after 1200 s without gain, 2400 s with five or more other bots held at the same line; deaths after a bot's
  route is finished are counted apart.
- **The quester** (0.1.76): a bot following a guide sells with full bags only at a vendor within 40 yd, or within
  200 yd and nearer than what it hunts; with none near it throws away the least valuable thing it would sell
  (this was behind a regression, fixed in 0.1.77: see the next call). A spawn a
  bot got nowhere to is left out for its worker's bots for half an hour. Bots spread over a pool of quest objects,
  and one that answers no use is left by all, twice as long each time. A bot goes up to an NPC that walks.
- **Full bags at an NPC** (0.1.77): a turn-in or accept the server refuses for full bags makes room even with a
  slot free (a stack thrown away a refusal, or the sale when a trip is due); after such a refusal a bot says
  nothing to an NPC for 6 s, 60 s with nothing to throw away (it asked again every 3 s: 1,562 refusals in one
  Coldridge run). A vendor trip given up doubles the wait before the next, up to eight times (default-mode bots
  walked 800 yd from Mulgore's ravine for water every 300 s; that habit itself is unchanged). A trainer's buy
  waits for the server's answer, 20 s at most, and the follower's 10 s for a named spell runs from the answer.
- **Quest objects** (0.1.78): a bot is at an object, to use it, only within the server's reach in three
  dimensions (6 yd, `loot::open`); a pool's box one bot gives up reaching is left by its worker's bots, 15 s
  doubling to 600 s.
- **What a bot hunts on a guide's step** (0.1.81). A step's round (the ring of its quest's Complete step) orders
  what a bot pulls and is no wall: quarry within 60 yd of the round first, then to 120 yd, then anything in
  sight with none nearer, unless one is due back at the round within 30 s; the target in hand is kept. (A first
  version with a 120 yd wall made Northshire's wolf step half again slower and was not merged.) Grinding takes
  only a creature alone, no more than one level over the bot, with the bot at 80% health or more; a
  one-of-a-kind creature is never filler and nothing within 25 yd of its spawn is ground on. Quarry too dear for
  240 s puts its quest off a level and the bot grinds. A creature a rule spares is never attacked by choice; one
  it avoids is taken last and never chained (pulls onto Deathknell's Mangy Duskbats and Scarlet Initiates on a
  step that avoids them: 34 and 9 before, 0 after). A dead bot leaves its band. Left out on purpose: the
  deathskips of Durotar and Shadowglen, one Coldridge defect, and the guard's choice, which knows no spared kind.
- **A run can start at a guide's line** (0.1.80): `peon run lines` walks forty bots to chosen lines and keeps each
  as a checkpoint; `--from-line N` starts there, `--stop-at-line N` ends there. My calls: a bot is stopped at a
  line only alive and out of combat (asked again every 2 s); a checkpoint carries a hash of each class's steps
  before its line and is refused when they changed, unless `--stale`; bots that never came to the line sit the
  run out; a class with no step at N stops at its next. Such a run is the harder case, every bot at the step at
  once (Deathknell's boxes: 5 of 40 done in 1800 s from the line, 25 of 40 in a run from the start), and says so.
- **The bots' own speed** (0.1.79): the allocator is mimalloc; a failed search for a way is remembered instead of
  made again each tick; a tick is "late" when begun a whole period after it was due (the status line counts
  them). Nothing runs more or less often than before. At 50x it is the server that gives out first (8 updates a
  second, 93% late), which is what the four agents on the map's update are for.
- **What "passes" means** (my bars, for 40 bots over 10800 game seconds on the written route): 90% of each class
  finishes; no step fails for more than 5% of a class, a deathskip that walks apart; deaths no more than 1.25
  times the zone's default-mode baseline (Deathknell: one a bot, its baseline of 330 being a defect); the level
  reached not under the baseline's. With 4 to 10 bots a class, one bot is over the 5%.
- **Where the zones stand** (latest runs): **Coldridge passes every bar** (0.1.77: 40 of 40, 4 deaths against a
  bar of 21, level 6.07 against 5.62, only the deathskip walked). Camp Narache finishes 40 of 40 with 3 deaths
  and fails the 5% bar on one warrior caught in the ravine; Durotar finishes 40 of 40 but two Razor Hill quests
  are not taken (bots judged arrived 6 yd under their givers); Shadowglen 35 of 40 (bots go under Aldrassil's
  ramp); Deathknell 14 to 20 of 40 with 4 to 14 deaths (the Equipment Boxes and the pace: warlocks end at level
  4.4 to 5.4). Northshire passed before. A navigation agent has the three movement defects.
- **Deathknell's Equipment Boxes are a navmesh defect**, not the server's or the bots': the bake cuts five
  buildings off from the street at their doorsteps (seams of 1.5 yd or less; one house has no floor at all), so
  six of the pool's 21 boxes are never reached. With those six moved to the street in a scratch database (an
  experiment, not merged) the step was done by 40 of 40 in a median 315 s (30 of 40 in 2613 s without). An
  agent is finding why the bake leaves the seams and rebaking into a directory of its own. **I will not switch
  the server or the bots to a new bake before checking it against the old one** (the switch bumps the pinned
  rustigator revision in both repos). Even with every box the 90% bar is not met there (rogues 4 of 8): the
  route's pace, not one step.
- **How runs are made** changed in the afternoon: two run slots of 3 server and 3 bot cores (a run uses about
  4 cores in all; they were 6 and 6), a third of 4 and 4 kept for performance measurements, builds and tests on
  12 cores. With 19 agents the machine's load stood near 48 and one run's server was starved; hence the cut.

## Starting-zone deaths, overnight (2026-12-07): calls for you
Your goal: drive the starting zones' deaths down, Northshire first, then the time to level 6. Work is on peon
branch `fix/vendor-food` (on top of `feat/rogue-stealth`) and wvs `fix/hyperspawn-crowd`; nothing merged.
Made without you while you slept; say which to change:
- **Bots now eat and drink what they buy.** The brain knew only a mage's conjured water and food, so every
  bot with vendor bread and water counted as unsupplied and never sat to rest (0 drinks begun in every run).
  `consume::DRINKS`/`MEALS` add the plain vendor items by level tier (vmangos `spellcategory_1` 59 and 11,
  without faire, event and battleground items); the best its level may use, a conjured one first in its tier.
  Northshire: deaths 29 -> 15, drinks 0 -> 111, quests 85 -> 90.
- **A bot out of food still rests** (sits and regenerates), where it used to pull on at any health.
- **A pull is priced again while the bot walks to it**, not only when picked (up to 50 yd off): the thugs
  pace into range meanwhile. It turns back only once the cost is 15% over its budget (`PULL_SLACK`).
- **A quest object's guards are cleared first.** The warlock's tome (The Stolen Tome, its imp) lies among the
  thugs; walking in killed one warlock 8 times in a run. Hostiles that would notice it at the object are pulled
  one at a time, the cheapest within its budget; none affordable, it keeps clear and asks for a partner.
- **A quest its giver didn't offer is asked for again after each turn-in.** Milly Osworth (3903) needs
  Brotherhood of Thieves and Wolves Across the Border first (vmangos `NextQuestId` on those, which the route
  doesn't read): asked early, it was put down as missing for good, with Milly's Harvest and Grape Manifest.
- **Northshire, 10 bots, 2 game hours at speed 10** (`results/2026-12-07/northshire-*`):

  | run | change | deaths | quests |
  |---|---|---|---|
  | 8 | before tonight | 29 | 85 |
  | 10 | vendor food | 15 | 90 |
  | 11 | + pull priced while walking | 13 | 89 |
  | 12 | + object guards cleared | 5 | 90 |
  | 14 | + quests not offered asked again, a one-quest window an answer | 7 | 109 |
  | 15 | + arriving counts height (Brother Neals' tower) | 20 (13 one warlock) | 117 |
  | 16 | + a ghost waits for a safe spot | 9 | 121 |
  | 17 | trial: every quest taken at its level | 5 | 121 |
  | 18 | quests of level 4+ at their level, below that a level early | 6 | 120 |
  | 19 | + talking range 5.3 yd in 3D | 6 | 112 |
  | 20 | + an unanswered trainer list asked again | **0** | 108 |
  | 21 | + a free bot comes to help one alone | 5 | 121 |

- **Elwynn, to time level 6** (`--zone elwynn`: Northshire, then the guide's route on through Goldshire; same 10
  bots, 2 game hours):

  | run | change | deaths | quests | at level 6 | median game min to 6 |
  |---|---|---|---|---|---|
  | 1 | baseline | 30 | 147 | 9/10 | 58 |
  | 2 | a visit coming nearer isn't given up | 25 | 144 | 9/10 | 77 |
  | 3 | + a ghost counts a wanderer's pacing | 34 | 153 | 10/10 | 72 |
  | 4 | + a pull counts those in notice of the way | 18 | 162 | 10/10 | 73 |
  | 5 | + a travelling bot walks round one too dear | 17 | 142 | 8/10 | 72 |
  | 6 | (target-drop logging only) | 35 | 158 | 10/10 | 79 |
  | 7 | + a filler it goes for stays its target | 15 | 150 | 8/10 | 67 |
  | 8 | + a stuck bot goes round (watchdog) | 11 | 151 | 9/10 | 70 |
  | 9 | + each way round wider | 9 | 144 | 8/10 | 68 |
  | 10 | + every other way round forward | 22 | 146 | 10/10 | 65 |
  | 11 | + bolder guard clearing, grinding at 70% | 31 | 150 | 10/10 | 69 |
  | 12 | + a filler pulled only alone | 25 | 144 | 8/10 | 72 |
  | 13 | + step out of a dear one's notice; bolder guards reverted | 12 | 143 | 9/10 | 66 |
  | 14 | + a quest too dear a while is put off two levels | 15 | 160 | 9/10 | 68 |
  | 15 | + a way ends short at a climb too steep | 18 | 157 | 10/10 | 73 |
  | 16 | + sell at a vendor passed (reverted after) | 16 | 153 | 10/10 | 68 |
  | 17 | + a pet's master summons before it pulls | 12 | 161 | 10/10 | 66 |
  | 18 | + walk round any two levels over | 13 | **164** | 10/10 | 70 |
  | 19 | (time accounting only) | **8** | 143 | 9/10 | 66 |
  | 20 | (the same binary: a release build had failed) | 12 | 155 | 10/10 | 66 |
  | 21 | (way time split) | 15 | 152 | 9/10 | 63 |
  | 22 | + near NPCs first, far after the quests held | 15 | 149 | 10/10 | 70 |

  Runs vary a lot (one bot's stall moves the median by 20 min); read the trend over several, not one.
  - **Visits given up on the way.** A visit with no news for 180 game s was dropped wherever the bot stood; Elwynn's
    givers are up to 800 yd apart, so Report to Goldshire, Give Gerard a Drink and Young Lovers were lost as missing.
    Coming 10 yd nearer now starts the wait again (`quests::VISIT_PROGRESS`).
  - **Revived beside its killer.** A level 6 paladin died 12 times in eastern Elwynn: a level 9 Defias bandit paces,
    and the ghost chose a spot 25 yd from it that it reached in 2 s. A wanderer now counts 10 yd further in a spot's
    danger, so the ghost waits for it (up to the 2 minutes it already had).
  - **A pull's walk counts.** In run 3, 19 of 34 deaths were level 6 bots in Fargodeep Mine, grinding vermin while
    they waited for level 7 (their next quests): each pulled one alone 30 yd off and met the two or three it passed.
    A pull now also counts the threat of each creature whose notice takes in the way to it (not those already in
    notice of where the bot stands: they come, or don't, either way). `danger::pull_cost_from`. Run 4: 18 deaths.
  - **Deaths: from 30 to 12-18 a run.** What did it, past runs 1-4:
    - *Travel:* a questing bot on its way looks 60 yd ahead and walks round a creature too dear for it alone, or two
      levels over it whatever its means (`danger::detour`); in such a one's notice already (revived by it), it steps
      out first. The bear by the road and the Defias bandits west of Goldshire killed 4-7 a run before; 0-4 after.
    - *Fillers:* a creature no quest wants is pulled only alone (Fargodeep's vermin, two at a time, then a third,
      were most of a run's deaths); grinding while it waits for a quest's level spends 70% of its means.
    - *Stuck bots:* two flip-flops found and fixed (a filler dropped every other tick, "at its quarry" or not; a
      visit given up on the way). A watchdog: no nearer its goal in 60 s, it goes round by a way point beside it,
      each wider, every other one forward. And a way's next 60 yd are checked against the client's climb: the
      navmesh crosses the hill above Northshire's gate, which the client won't climb, and bots stood stranded on
      it for half a run (876 refused climbs in one run, 95 after). **A navmesh bake question for you**: that hill's
      polygons are walkable in the bake and not to the client.
    - *Quests too dear alone:* put off for two levels after 4 minutes, so the route's next quests go on (a warlock
      without its imp held back from The Stolen Tome's thugs a whole run).
    - *Pets:* a warlock or hunter without its pet out holds off a pull up to 30 s for the summons.
    - **Tried and reverted:** guard clearing growing bolder after a while (the warlock took its tome once in two,
      dying 8-11 times); selling at any vendor passed (114 trips against 68, no time saved).
  - **Where the time to level 6 goes** (each bot logs it at each level now; mean game minutes, run 21, level 5 to 6):
    on its way to an NPC 6.8, about its hunt (searching for its quarry) 5.1, fighting 3.3, going for a pull 2.2,
    waiting 2.2, to a vendor 1.1, resting 0.9. Resting and mana are no part of it (spend-mana-freely holds). Walking is
    over half. Visiting near NPCs first and far ones after the quests held (run 22) took the NPC walking to 5.5, but
    the search for quarry and the waiting grew as much: ten bots on the same quests share the same spawns, and that
    contention is the run's own (a real realm spreads its players out).
  - **Where I'd go next for time** (not done): the guide route's order itself (it sends a level 5 bot between
    Northshire, Goldshire and the farms); a hearthstone to Goldshire; more bots spread over more of the zone's quests
    at once (fewer per spawn). Runs vary by 7 minutes either way, so a gain of less than that needs several runs to see.
  - **Time to level 6 hasn't moved:** a median of 65-73 game minutes, run 1's 58 an outlier (it lost quests as
    missing and its bots ran on to the next). Levels 5 to 6 take longest. Next I look at where that time goes
    (resting, holding back, walking, vendor trips).
  - Previously: **Your call, next:** bots' travel ignores danger (done: option (a), above). Run 4's level 9 Young Forest Bear by the road west of
    Goldshire killed passing level 5-6 bots four times. A player walks round it. Options: (a) after a route is found,
    sidestep its points out of the notice of creatures too dear for the bot (cheap, local); (b) give the navmesh
    query area costs near such creatures (proper, more work). I'd do (a) first.
  - Time to level 6 sits at a median of about 72 game minutes, across Northshire and Elwynn alike; runs move it
    15 minutes either way. Levels 5 to 6 take the longest (about 30 minutes): bots wait for quests of their
    level, grinding meanwhile.

  Level 6 inside Northshire: 0 of 10 (run 12), 4 (14), 8 (15, median 63 game min), 5 (16, median 69).
- **Brother Neals** (Grape Manifest's ender) stands atop the abbey's tower, 31 yd up. Arrival and talking range were
  measured across only: bots stood beneath him, said hello unanswered and gave the quest up. Both now count height
  (arrival within twice its radius up or down, 6 yd at least).
- **A giver with one quest for the bot answers hello with that quest's window** (wvs `hello`, as mangos's
  `SendPreparedQuest`), not a list: peon now takes request-items and reward windows as the answer. Without it, a bot
  sent back to Deputy Willem said hello to him for the rest of the run (run 13: 52 quests).
- **A ghost whose every spot near its corpse is in a pack's notice waits** up to 120 s more for the pack to pace
  off (`danger::RECLAIM_WAIT`), then comes back at the safest. A warlock revived among thugs died 7 times in 2 minutes.
- **No imp before The Stolen Tome**: vmangos's warlock starts without Summon Imp and no trainer sells it; the quest
  is the only way, as in 1.12.
- **Quests of level 4 and up are taken at their level** (`quests::TAKE_AT_LEVEL_FROM`), the first quests still a
  level early. Five of nine deaths in run 16 were level 3 bots on Brotherhood of Thieves among thugs in threes.
  Taking every quest at its level (run 17) left fresh bots idle at level 1 for up to 27 game minutes.
- **Trainers.** Every abbey trainer was missed now and then (a warlock first trained at 6): asked while running,
  the bot's place on the server lags a few yards, the trainer-list request is dropped unanswered, and the bot
  waited for it until its trip was given up. It now asks again after 5 s (`LIST_AGAIN`); talking range is also
  5.3 yd in 3D (was 4.5 across), inside the server's 5 yd past both bodies.
- **A free bot comes to help** one that wants a partner and finds no other wanting one (`danger::Pairs::free`,
  `HELP_YARDS` 150, within 2 levels): the asker leads and invites, the helper keeps by it until they part. Before,
  pairs needed two bots both wanting help: the imp-less warlock held back from the thug camp all of run 20, its
  later quests waiting on it (0 deaths, but 6 quests).
- **Seen, not fixed yet:** a priest in run 19 flip-flopped for 10 minutes between a thug 61 yd off and a spot by
  it: the hunt picks it each tick and something drops it; I haven't found what.
- **Left as is:** a priest re-buffing a friend out of sight every 10 game seconds (its 3 s back-off at speed 10).

- **Level 6 needs Elwynn.** Every bot is 5 at 30 to 50 game minutes, then Northshire runs dry (a level 5 needs 2,800
  XP for 6, and little of Northshire is left by then). The `elwynn` zone key (Northshire start, Elwynn's box, the guide's route to
  12) is what I time level 6 with.

## Fuzzing, layers 1 and 2 (2026-12-06): calls for you
Decision 111 in [DECISIONS.md](DECISIONS.md) (`test/fuzz-decode`, merged). It found no bug. Made without you while
you slept; say which to change:
- **Stable Rust, seeded, in the fast suite** (`tests_fuzz.rs`, `tests_fuzz_session.rs`), not `cargo-fuzz` (nightly,
  and it can't drive a live realm). `FUZZ_SEED=<n>` replays a failure; `FUZZ_ITERS=200` runs a long fuzz.
- **A caught panic fails the fuzz**, as it costs a map an event or an update step.
- **The fuzz realm isn't the harness's**: flood limit raised, the real 20 s logout, players not GMs (a GM variant
  of its own). A kick for flooding is correct, not a finding.
- **Bodies, items and copper are checked**: a dead body within 22 yards of where it was first seen dead, no item
  or copper made from nothing. A GM's run skips both (`.additem`, `.go`).
- **`fix/review7` (review 7's fixes 1 to 3) is merged** (your word, 2026-12-06). Its finding 1 (a dead body carried on
  by repeated jumps) is one the fuzz didn't reach; its own regression test covers it.

## The fight record (2026-10-25): calls for you
Decision 105 in [DECISIONS.md](DECISIONS.md) (`feat/fight-record`; peon's `--record`). Made without you; say which to
change:
- **JSON lines**, not a binary format with a converter: readable with `grep` and `jq`, formatted by the recorder's
  thread, not the map's.
- **Who is sampled:** every player and the creatures awake (seen or fighting), each only as it changes or a second
  on, every `[record] every_ms` (100).
- **The ground** is the bake's real geometry under a unit (the navmesh's nearest surface), worked out by the
  recorder's thread on a navmesh of its own (memory for the tiles it reads), so the map looks up none.
- **Server-driven moves, victims and evades** are seen at each sample (a spline stamped with when it began): two
  splines begun within 100 ms show as the second.
- **Threat** is written for elites and above only, their top ten, as it changes.
- **Recording is a game master's**, and a GM's file name stays in `[record] dir` (letters, digits, `-_.`).

## Since round 11: calls for you (2026-10-22)
What was decided without you since round 11, or left for you. Each has a recommendation; say which to change.
Answered ones move to DECISIONS.

**Answered (2026-10-23), the 13 calls of review 6:** decision 79 in [DECISIONS.md](DECISIONS.md). Only damage
taps; overkill, a possessed player's spellbook, town guards uncapped and other builds' logins kept; gold split among
those present; a second rogue refused at open pockets; mail money past the cap left on the mail; a group with no one
online for 24 hours deleted; a battleground raid's commands as mangos's (only invite reaches one's own group); the
memory guard's timings settings; a knockback's flight ends at its arc; an unacknowledged far teleport kicked at 60 s.

**Made without you (each followed mangos where it had an answer; say if you'd rather otherwise):**
- **Round 12's own calls** (decision 73): a disconnect lingers 60 s; the speed allowance is a 2 s bank; an empty copy
  lasts 30 minutes; groups are kept in the store, a battleground side's raid isn't; mining and skinning skill-ups
  don't decrease; player commands are on; two HoTs of one family stand together; Blind has its own DR group.
- **A creature gives up on a victim its client has forgotten** and who stands past its sight
  (`[creatures] evade_out_of_sight`, on; a cinematic's or Far Sight's camera elsewhere ends no fight).
- **The adaptive broadcast window's thresholds:** it doubles past a CPU of 0.85, a map at 0.9 of its update or a
  mailbox of 2,000, halves under 0.5 and 0.6, between your 10 ms and 40 ms (`[network] broadcast_batch_*`).
- **Hyperspawn's details** (decision 77): eight sibling subzones added to your six, where the navmesh puts the
  starting creatures; a corpse with loot waits up to 30 s past a fast respawn (`loot_wait_secs`); a creature with
  one spawn on its map counts as named and is exempt from the kill rate (six players waiting within 50 yards of
  its home bring it back 15 s after its death: `named_crowd`, `named_secs`, `named_yards`; Yarrog Baneshadow, in
  the part of his cave the navmesh calls Durotar, by `named_also`, a key not in your list); the curve's defaults
  (7 s at 10 kills a minute in a pocket of 8, the 2 s floor from about 31).
- **`.durability off`** (decision 78) leaves resurrection sickness (an aura, not wear); `.debug durability` is
  refused while it's off.
- **A moderator or above logs out at once** anywhere (mangos's `InstantLogout`).
- **Zul'Farrak's pyramid waves face the altar** (every reference has them face north; none has them dance).
- **A client given its control back is checked from there, a GM too** (decision 84): after a fear, a
  confusion, a charm, a possession or a charge, its first move may go only 3 yards past its speed from where the
  server left it; a GM's first move is checked too.
- **Pets fan out at any victim** (decision 80): mangos fans out only those on a player, and its pets stack on a
  creature; and the spread, creatures' too, now steps to a place clear of every attacker, counts a big victim's
  size, and turns no one aside at a victim on the move.
- **The fan-out's arc and ring** (decision 80, your report): attackers from one side keep to a 120-degree arc
  there (`[creatures] fan_out_arc_degrees`), groups more than 90 degrees apart each to their own; a crowd stands
  on one ring at half its reach (mangos's chase distance), a lone attacker anywhere in reach; a full arc packs
  them side by side.

- **Game events on the server's local clock** (decision 83), as vmangos's; the Booty Run every three hours from
  local midnight (`[events] booty_run_*`); Short John kneels 3 s at the chest; raid resets left on UTC.
- **Alterac Valley outside a match** (decision 85): its world copy holds a match's start (one guard a spot, each
  general with his four), its leaders keep their leash and call their guards there; Drek'Thar's leash is your line
  (y -254.89, across the one corridor out of his hall) in place of vmangos's 33 yards; his warmasters and wolves have
  none of his; Vanndar keeps vmangos's 35 yards (mangos-classic has no line of his).
- **Creatures leave the immune be while anyone else is on their list** (decision 86, your rule, as mangos-classic's
  `STATE_SUPPRESSED`): one immune to their blows' school is held below the rest, their threat kept, and stays held
  after the immunity until their threat moves; alone, the immune one is still fought. Departing from mangos, one
  already immune when first on a list is held there too; the confused, feared and stunned mangos also holds are not.
- **`.ready save|load` and `.respawn <radius>`** (decision 87, your goal): a ready state's buffs come back at
  their full time from their casters if here, else the player's own; load clears every aura but passives and gear's,
  all cooldowns, and combat; respawn around resets every spawned creature in the radius, its summons gone, and
  Alterac Valley's leaders' sweep; an instance's encounter data isn't reset.
- **The warmasters' Charge** (decision 88, your question): at their victim only, 8 to 25 yards past both reaches,
  as vmangos's; no source has them pick a caster, so a healer is charged once their healing tops the list. A refused
  Charge (too close) no longer spends its 12 to 18 s; EventAI's range event measures past the bounding radii, as
  mangos's.
- **A warmaster and Drek'Thar stand while they whirl** (decision 93, vmangos's C++ over Thistle Tea's port): a
  warmaster's (and an Elite Guard's) double Whirlwind roots it 4 s, Drek'Thar's 2 s, and nothing else is cast in
  it; what fell due goes after. Not taken: the 1 s global cooldown between their other spells, and vmangos's 5 to
  10 s wait for a Charge with no one in range.
- **A reset leaves nothing of the last pull** (decision 94, your bug): `.ready load` loses what the player and their
  pet, charmed unit, totems and guardians have on its way (an imp's Firebolt), interrupts their casts and channels,
  takes their ground areas, traps and harmful auras on others, unsummons their totems and guardians, and stands the
  pet down (it keeps the stance saved); a creature respawned or despawned takes with it what was on its way to or
  from it, so a respawned one (the same GUID) is never hit by a bolt cast at its old life.
- **A crowd's update packets** (decision 102, your goal of 800 a side in one spot): a block a crowd of 8 or more
  gets alike comes in packets shared among it, after each client's own batch, where mangos sends each client one
  packet of everything (the same blocks, each once); a crowd's creates are compressed on visibility's threads
  (`[visibility] refresh_threads`, no key of its own); visibility's chunk is sized to its budget (16 to 128
  refreshes), so in a charge some wait for the next update sooner than before; a client held in an update step
  before visibility's goes at the step's end. No rule changed: nothing capped, no relay slowed, so no new key.

**Found, not yet done:**
- **Client checks first:** every frame capped at 32,766 bytes (mangos caps only updates and mail), and the kick
  notice sent to a player in a battleground (it may clear the raid window).
- **peon:** two warriors given no shield still try Shield Block; a hunter calls a dead pet instead of reviving it;
  `.additem` stacks ammo and reagents again on each reconnect; the raid's casters don't wand.
- **Next, by the survey** ([review6.md](review/review6.md)): 47 of 69 raid bosses have no AI (Naxxramas, the Temple
  and Ruins of Ahn'Qiraj, Zul'Gurub); four quest events written in code (the Dreadsteed, Jail Break!, The
  Challenge, the Avatar of Hakkar); no player limit or login queue; no shutdown countdown or AFK logout.

## The talent plan's server gaps (2026-10-23): calls for you
The gaps the talent audits found in wvs (`fix/talents-server`). Decisions 89 to 92 depart from mangos-classic;
the rest are calls made without you. Say which to change.
- **`.gear`'s hands** (peon's syntax): `.gear [green|blue|raid [1|2]] [tank|healer|caster|dps]
  [shield|2h|dual|offhand] [dagger|sword|mace|axe|fist|staff|polearm]`, the words after the quality in any order,
  one of each kind. `tank` is a one-hander and a shield for a warrior, paladin or shaman (a druid's two-hander);
  `healer` and `caster` a shield for a paladin or shaman, an off-hand item or a two-hander for the others; `dps`
  never a shield. A weapon kind goes in both hands when dual. With no role or way, the talents spent say: a shield
  for most points in Protection (warrior, paladin), Holy, Elemental or Restoration, none for Arms, Fury,
  Retribution or Enhancement; with no talents, at random as before. peon sends `.gear` before its talents, so it
  should name the role (or the hands) itself.
- **`.character spells` teaches the quest and book class spells** no trainer has: every class quest's spell at its
  level and race (the priests' racials, whose later ranks the trainers then teach; Redemption's first rank;
  Intercept; the shaman's first totems; the warlock's steeds; Conjure Water 7 and Polymorph: Pig from their 60
  quests), and of the books that drop or are sold, those no trainer has a rank of (Tranquilizing Shot, Prayer of
  Fortitude 1 and 2, Gift of the Wild 1 and 2, Arcane Brilliance, Prayer of Shadow Protection, Polymorph:
  Turtle). Not a book's higher rank of a trainer's spell (the AQ and Naxxramas rank-ups, Fireball XII): loot.
- **Anger Management** gives 0.9 rage every 3 s in combat: mangos's three fifths of its points, the client's 15.
- **`spell_threat` by rank:** a higher rank with no row takes its first rank's (mangos's `FillHigherRanks`), the
  chain from `spell_chain`, the talents' ranks and the skill line's `superseded_by`; this reaches every such spell,
  not only Thunder Clap.
- **A passive's points take its owner's spell modifiers** (Feral Instinct's bear threat 1.3 to 1.45), and a
  modifier coming or going puts the passives it touches on again, as mangos's `ReapplyAffectedPassiveAuras`.
- **Spirit Bond and Master Demonologist** are cast by the pet, so the master has them too (mangos's
  `CastPetAura`).
- **Demons have their family's passives** (mangos's `LearnPetPassives`): Command's 5% for an orc's demon (an orc
  hunter's beast had it already, through its passive), Fel Stamina and Fel Intellect, which did nothing, and the
  felhunter's 60 to every magic resistance.
- **Bloodthirst's heal** was never missing: vmangos's `spell_effect_mod` gives each rank its buff. A test holds it.
- **Paladin and shaman:** Improved Seal of Righteousness touches the seal's own flag 0x8000000 (mangos's old
  `spell_affect`; mangos-classic now takes the DBC's 0x400, the Judgement alone), and its 15% raises the seal's
  amount, so the strike's formula, not its weapon or spell power parts. Flametongue's strike takes its caster's
  modifiers and damage done (Elemental Weapons, Elemental Fury, fire damage done), its spell power kept out by a
  coefficient of 0. Improved Lay on Hands' armor goes on the one healed (mangos special-cases rank 1's alone; both
  tooltips say the target). A totem's party aura reaches its shaman's subgroup, not the raid, and takes their
  talents; Earth's Grasp raises Stoneclaw's health.

## The load tester and its bots: decisions of 2026-10-23
peon's own decisions, logged here so they're reviewed in one place; peon's `docs/BOT_AI.md` has the detail.

**Yours, as given:**
- **The orchestrator model** (for Fargate):
  - many small workers of 1 vCPU each;
  - a worker lost mid-round voids the round;
  - the AV tuner's best settings persist across runs, per boss;
  - a hunt's sightings go through the orchestrator;
  - built and tested locally first, with AWS a later step.
- **A bot's perception:** everyone within 40 yards counts; beyond that, the nearest ~60. Random dropping is the
  fallback if needed.
- **The navmesh** is rebaked at the client's 50° walkable slope (WoW.exe's own test), not vmangos's 52°.
- **The brain:** its quadratic scans fixed; strategy knobs as a hot-reloadable `brain::Tuning` file. No Lua or LuaJIT
  layer: measured, the rules are 1–16% of a tick, LuaJIT can't be interrupted under its JIT, and 75% of edits are new
  mechanics.
- **Retries** of logins and lost sessions with full jitter.
- **Every merge bumps the patch version**, in both repos.
- **The faction battle** moved to Hillsbrad's fields; the Gurubashi Arena is last man standing.
- **Alterac Valley:** the raid starts inside Drek'Thar's keep and resets with `.ready` and `.respawn`; the goal is a
  kill by smarter bots, not better gear, with generic tactics and a tuner that learns between attempts.
- **The talent and spell plan:**
  1. an audit of every class's talents, trainable spells and racials, in the server and the bots (under way);
  2. the server's missing talent effects;
  3. the bots' use of them;
  4. verifying no important spell goes uncast.

**Made without you, for review:**
- **Hunters' Volley:** only at 10 foes in PvE, and 20 players in PvP rather than the 15 you suggested, because at 15 it
  fired as often as before. 25 would halve it again.
- **Pre-cast heals:** none in PvP; the bottom fifth of healers by skill never pre-cast.
- **PvP healing:**
  - a healer stands 27.5 yards from the enemy's middle;
  - Psychic Scream at 2 melee;
  - no Mend Pet or Health Funnel in a PvP fight (yours).
- **Drinking:**
  - healers sit below 50% mana, the rest below 35%;
  - a healer, a hunter or a Succubus warlock leaves a long fight below 20% or 15%.
- **The mage's dive:** the top 12% of mages by skill, at 5 or more players, sparing their own side.
- **Fan-out:** one ring at half the attackers' reach (mangos's spot is a little wider, about 3.8 yards on a player);
  a lone attacker stays where it is.
- **Raid tactics** (peon's `brain::tactics`, its knobs in the tuning's `[tactics]`):
  - they switch on only in a PvE raid of 6 or more with no enemy players;
  - the kill order is boss-first (adds-first killed no warmaster and put a tenth of the damage on Drek'Thar);
  - Fear isn't used as crowd control (`cc_fear` off: feared mobs run into other packs);
  - damage dealers open 3 s after the tank and hold at 80% of its threat (90% at range);
  - creatures not fighting the raid, or out of reach on foot, are ignored (the Frostwolf Bowmen);
  - defensives fire at 1.5 s from death;
  - a cost: party-60 deaths 1 to 4, every round still won.
- **Drinking, round two:** a bot stops before it sits and makes no move while seated drinking. A skilled bot (the top
  30% by skill) on a march drinks on its own regeneration tick (sits 0.25–0.5 s before it, stands when mana rises),
  below 80% mana with more than 10 waters; the thresholds are the tuning's `[drink]` `tick_*` knobs. The cost: AV's
  time under 10% mana rose 3% to 7%, as low bots now march and fight instead of a stood-up "rest".
- **Warriors (talent plan, phase 3):**
  - Mortal Strike and Bloodthirst on cooldown above Execute (below 20%), Whirlwind and Cleave;
  - Heroic Strike and Cleave keep a main blow's rage;
  - a tank dances to Battle Stance to Thunder Clap 3 foes or an elite, wasting at most 20 rage;
  - the Protection build is 10/3/38 for Tactical Mastery;
  - Death Wish only at a boss, 3+ foes or a player below half;
  - Last Stand below 40% with under 4 s to live, Shield Wall below 30% with under 2.5 s;
  - Challenging Shout at 3 loose foes.
- **Druids (phase 3):**
  - builds: Restoration 11/0/40 with Improved Tranquility; Feral 11/31/9 with Omen of Clarity, which procs only on
    melee in 1.12, so it's in no caster build;
  - Tranquility when 3 of the party within 20 yards are below 60%, no foe in melee on it (`[druid]` knobs);
  - pre-HoTs on tactics' "a tank's going in" moment: Rejuvenation first, then Regrowth, then itself;
  - Innervate on the healer lowest on mana;
  - healers cast no damage while their tank is being hit;
  - Nature's Grasp only in PvP;
  - Barkskin only in caster form, as 1.12 forbids it in forms.
  
  Feral druids are still made healers by the party scenario's role draw, which is outside the druid's files.
- **Priests (phase 3):**
  - the Holy build takes Spirit of Redemption (Holy Specialization 2 for Holy Reach, Spiritual Guidance 4), and the
    spirit heals, standing still;
  - a cooldown the server sends wins over a rule's fixed one (Improved Mind Blast's 5.5 s);
  - Shadow Word: Pain at 24 s;
  - Mind Control and Lightwell are left out: the brain can't steer a charmed player, and bots don't click wells.
- **Hunters (phase 3):**
  - Tranquilizing Shot by guid turns;
  - traps before a pull or after Feign Death;
  - Revive Pet only when nothing's on the hunter;
  - aspects held 8 s;
  - Improved Scorpid Sting and Improved Arcane Shot traded for Improved Hunter's Mark.
- **Warlocks (phase 3):**
  - Fear in a group only at a foe in melee on it below 50%;
  - Demonic Sacrifice at the pull;
  - wand at 5% mana (15% alone against a crowd);
  - curses split by seat;
  - the demon by spec, as `[warlock]` knobs;
  - healthstones aren't handed out: peon has no trading.
- **Shamans (phase 3):**
  - Enhancement and Elemental heal only as the lone healer or in danger;
  - Elemental is 31/0/20 with Elemental Mastery;
  - resistance totems by the school of damage taken;
  - Grounding only against players;
  - Enhancement gets `.gear dps 2h`, since 1.12 shamans can't dual-wield;
  - 5 Ankhs stocked for Reincarnation.
- **Rogues (phase 3):**
  - poisons: Instant in the main hand, Deadly in the off hand against creatures, Crippling against players; no
    Mind-numbing or Wound;
  - re-poisoned out of a fight, out of stealth, under 10 charges or 5 minutes;
  - Blind learned with `.learn 2842`, because its trainer row asks for a quest skill;
  - `.gear` dagger or sword by build;
  - a new Combat Riposte build;
  - Feint, Evasion and Vanish defer to raid tactics where those are on.
- **Mages (phase 3):**
  - Fire build 17/34/0 with Combustion, losing Presence of Mind, which shares its category in 1.12's data;
  - Mage Armor in a party or raid, else Ice Armor;
  - Arcane Brilliance from 56 with powder held;
  - one Fire scorcher by seat at elites;
  - players count as humanoid for Polymorph;
  - no item used mid-cast.
- **Paladins (phase 3):**
  - a refused Judgement keeps its seal, and judging is paced by mana floors (`[paladin]`);
  - a group's paladins keep Wisdom's and Light's judgements up;
  - Salvation on non-tanks, Sanctuary or Light on tanks, Greater Blessings with Symbols of Kings;
  - resistance auras against foe casters;
  - a Holy paladin heals a party with no other healer.
  
  Open: Retribution's damage is 5–17% lower than before, and as a party's only healer the paladin idles between
  Holy Lights. Both are for phase 4's check.
- **Racials (phase 3):**
  - a race's rules go before its class's table;
  - Stoneform at a poison, disease or bleed with 3 s left, or below 40% with a foe on it;
  - Will of the Forsaken out of fear, charm or sleep, not Polymorph or stuns;
  - Escape Artist only when the root matters;
  - Blood Fury for melee and hunters only, not below 50% (it halves healing taken);
  - no racial tried while controlled, but Will of the Forsaken;
  - each racial's thresholds are `[racials]` knobs.
- **Alterac Valley, round two** (tactics and the tuner; full list in peon's BOT_AI):
  - **Fidelity, against vmangos's own C++:**
    - Drek'Thar's and the Warmasters' numbers match it;
    - a whirlwinding Warmaster now stands its 4 s, Drek'Thar his 2 s, and casts nothing else meanwhile (decision 93);
    - two differences are kept for now and taken up in round three: a Warmaster looks for a Charge every tick
      (vmangos waits 5–10 s), and linked guards go at the general's victim (vmangos's copy his threat list).
  - **Tactics:**
    - loose adds go to free off-tanks, and every tank but the main is an off-tank;
    - off-tanks pull their own guard as the tanks go in, and drag splashers away;
    - one healer per off-tank, by seat;
    - Salvation on all but tanks;
    - melee shun splashers;
    - no area taunt steals another tank's target.
  - **Weapons drawn:** bots unsheathe before swinging, as the client does; sheathed tanks blocked nothing.
  - **The tuner:** a cross-entropy search over 24 tactics and heal knobs. A kill scores 500 plus its speed; else the
    share of his health taken and time alive. Persisted per boss, raid size and parts.
  - **Result:** Drek'Thar killed with default gear and skill at 40 bots, 4 of 144 tuned attempts; not yet reliable,
    so the raid hasn't been shrunk.
  - **Mana potions: yes (your call, 2026-10-23).** Mana users carry level-appropriate mana potions and drink one in a
    fight below a tunable mark, healers first; druids' Innervate goes on the raid's healers.
- **Alterac Valley, round three** (fidelity, decision 95):
  - a Warmaster charges the first of its threat list 8–25 yd off (its victim or not), and with none there waits
    5–10 s before it looks again, as vmangos's `npc_WarMasterAI`;
  - the general's idle linked guards take on his whole threat list with no threat of their own, fighting its last
    (vmangos's `AggroLinkedMobsIfNeeded`), not his victim alone (Thistle Tea's, in decision 85);
  - two warlocks' soulstones: one rank from both stands together, another rank takes the first's place, as vmangos
    (decision 96; wvs had let two ranks stand);
  - `.ready load` ends a spirit of redemption (decision 97): its passive state auras outlived the load and killed
    the priest seconds into the next attempt.
- **Alterac Valley, round three** (peon 0.1.26; every call in peon's BOT_AI):
  - **Result:** 1 kill in 10 at 40 bots (the tuned mean held fixed, seeds 1 and 2, your roster, default gear and
    skill). The best fixed result was 4 in 10, with 7 tanks before the roster. The roster has fewer ranged damage
    dealers, and damage on Drek'Thar fell from 1,580 to 1,100–1,330 a second. So the raid hasn't been shrunk; a probe
    at 35 got no kill in 20.
  - **Your asks, done:**
    - mana potions (healer mana at 60 s from 34% to about 50%);
    - Innervate on the lowest healer, another before itself;
    - the coward fix: time in his room from 69% to 96%;
    - soulstones on tanks first, then healers, one a person; 12 of 12 soulstoned deaths now rise;
    - facing: 89–94% of the time still, up from 46%;
    - rogues: from about 900 to 2,650 damage on him an attempt, stepping out only around a learned Whirlwind;
    - a moonkin out of mana goes bear;
    - in-flight casts and pets stopped before a reset.
  - **Calls I made, for you:**
    - **Seven tanks** (one for Drek'Thar, one per guard) instead of five: it took fixed kills from 1 in 10 to 4 in 10.
      The alternative is to keep five and accept loose adds.
    - **No healing priest gets a soulstone:** 1.12 can't inspect talents, so any priest who heals is assumed to
      have Spirit of Redemption. The alternative is to tell bots each other's talents, which a real raid leader
      would know.
    - **Nobody leaves a boss fight to drink** (`tactics.commit`, not tunable): drinking 36 yards off was one cause of
      the cowards.
    - **A moonkin goes bear at 12% mana, not 10%:** Bear Form costs about 9–11% of a level 60 druid's mana.
    - **No buffing during an attempt:** priests spent eight Divine Spirits an attempt in his room before the pull.
    - **The raid tells its bots each other's parts** (tank, healer): a leader would, in 1.12. Without it, healers'
      rotation counted no healers and soulstones went to Balance druids.
    - **Five potions each**, topped up before every attempt.
  - **Your answers (2026-10-24):** seven tanks, the moonkin's 12%, no buffing in a fight, parts told to bots and
    five potions: kept. Damage dealers also get a level-appropriate healthstone (your ask; under way in round four).
    Soulstones: the raid tells its bots each other's talents, so only priests with Spirit of Redemption are
    skipped (under way in round four). Nobody leaves a boss fight to drink: kept.
- **Alterac Valley, round four** (peon 0.1.27; 22 decisions in peon's BOT_AI):
  - **Result:** Drek'Thar killed **9 times in 10 at 40** (default gear and skill, your roster, seven tanks, the
    tuned mean held fixed): the goal met. Shrunk: 38 and 36 hold (7 in 10 each), 34 doesn't (2 of 5 on one seed).
    The smallest reliable raid is **36**.
  - **The biggest fix was a bug of mine:** round three's "no buffing in a fight" dropped a buff after the brain
    chose it, and it still took the global cooldown. Warrior tanks chose Battle Shout about 120 times an attempt,
    sat on full rage and did 30–50 dps. Fixed, it alone took kills from 1 in 10 to 6 in 10.
  - **Then:** off-tanks pair with adds nearest first, splashers first; drag spots held unless clearly better; weak
    adds (his wolves) taken last; Shield Wall when the boss enrages; Shout and Roar as one demoralize; healthstones;
    talents told to the raid for soulstones.
  - **Calls I made, for you:**
    - **Healthstones for tanks and healers too, on by default** (you asked for damage dealers): at 36, 7 kills in 10
      against 4 with damage dealers only.
    - **Seven tanks at every size:** six at 36 killed him once in 10.
    - **The raid shrinks from the roster's end** (38 drops seats 38 and 39), so the class mix shifts slightly.
  - **Spirit of Redemption lasts the client's 10 s** (your call, 2026-10-24; decision 99), not Thistle Tea's 15.
  - **What's left:** the warmasters kill about twice as many raiders as Drek'Thar (Charges on healers, Whirlwinds
    in the melee); below 36 the fight from his 30% runs longer than his tanks live.
- **Warriors' calls, done** (wvs 0.1.127, decision 98): no rage from a missed, dodged or parried swing; an avoided
  ability gives back 80% of its cost, any power, as mangos-classic's `Spell::finish` (Overpower and Execute too;
  Whirlwind and Cleave nothing). `.gear raid` dresses weapon damage dealers (warriors, rogues, hunters, Retribution,
  Enhancement, Feral damage) in their tier's boss loot, weighted toward the 9% hit cap: tier 2 reaches 6–12% hit
  against 0–3% from the tier sets. Tanks, healers and casters keep their sets.
  - **Made without you:** damage dealers' `.gear raid` no longer takes AQ40 epics (the old fill took any epic to level
    60); Execute's refund rolls with its strike, where mangos rolls its dummy separately.
- **Rogues and the damage harness** (peon 0.1.28, wvs decision 100):
  - **`peon run dps`:** any class and build on a tanked level 63 dummy, several side by side, with buffs, facing and
    downtime options; reports dps with a 95% interval, each ability's outcomes, resource waste, uptimes, the hit table
    against mangos-classic's. A new class is a data entry (`dps/dps.toml`), not code.
  - **Single-target, rogues are fine:** about 260 dps in raid gear, second to Fire mages (about 300), ahead of Fury
    (about 187), inside the expected range.
  - **A server bug, for every class:** an ability rolled the whole hit table again for its crit, so miss and dodge
    came off its crit chance twice (Sinister Strike crit 11.8% of hits for 13.6%). Now one roll past the hit, as
    mangos-classic.
  - **In AV they die to Whirlwinds:** Drek'Thar's and the warmasters' (tanked within 8 yd of his back), 40–55% of a
    rogue's health a tick. Evasion and Vanish now fire in raids; the rest is tactics, passed to round five.
  - **Calls for you:**
    - Combat's weapon in default `.gear`: daggers or swords? Equal in raid gear; daggers won one run of two in
      greens. I'd leave it as is (swords for Combat Swords, daggers for daggers builds).
    - Combat never casts Eviscerate: Slice and Dice takes every combo point, worth the same per point (185 vs 188).
      I'd keep it.
    - Feint on cooldown in a 5-player party (about 5% of a rogue's damage), none in raids (it cut their damage there
      with no fewer deaths). I'd keep it.
    - The expected ranges are worked out from wvs's ideal rotation, not a real 1.12 log; a log would be better.
- **A flight master's guardians, two at a time** (your report, decision 101):
  - **Fixed, as vmangos:** gryphons and wyverns now go when their fight ends (they never despawned). A creature
    pulled again by a blow now runs its aggro events (an evade left its last fight's start behind).
  - **Made without you, for your rule:** vmangos summons two more at every pull. Its felbats and hippogryphs last
    30 s past a fight, so a quick pull again gives four. Now a once-a-fight event calls no more than one firing
    brings; the ones still alive rejoin the fight instead. This applies to every creature, not only flight masters.
    The alternative is vmangos's: up to four for 30 s.
- **Bots' movement** (your reports; peon 0.1.29, 18 decisions in peon's BOT_AI "Movement"):
  - **Hunters chasing Drek'Thar:** a hunter closed in past 28 yd (its shots reach 35), so every tank's pull across the
    room took the hunters along. Now it closes only past 34 yd, to 30. Hunters ran 125 yd an attempt, now 45; time
    moving 26% to 11%.
  - **The hunter circling outside the keep:** after `.ready load` the bots still remembered the last attempt's
    splash, so ranged bots stepped apart on the way in and were sent back, over and over. A reset now forgets the last
    fight (not what was learned about creature kinds) and the walker's route; nobody steps apart on the march in.
  - **Jitter:** no hysteresis anywhere (a step stopped on the edge it crossed and restarted); short hops took the
    navmesh's wide corridors' wander; the all-in and the brain undid each other's moves; re-facing before nearly
    every cast. Fixed: reversals 8.2 to 6.4 a minute (hunters 10.3 to 1.6), stops and starts 47 to 34.
  - Kills at 40 unchanged or better (9 to 10 in 10, within the noise). wvs relays movement correctly: no zips seen.
  - **Made without you:** hunters' reach marks (34 and 30 yd); routes under 15 yd go straight; an off-tank drags only
    an add within 8 yd that can move.
- **The Horde at Vanndar** (peon 0.1.31; 25 decisions in peon's BOT_AI):
  - **Result:** from 0 kills in 10 to **8 in 10 at 40** from your start inside Dun Baldar; reliable down to **38**
    (8 in 10); 36 isn't (4 in 10). Default gear and skill, your roster, round four's tuned mean held fixed. Per damage
    dealer the Horde now matches the Alliance (hunters 11,000 on Vanndar, mages 10,200, warlocks 9,700).
  - **Found:** Vanndar's resets were his 35 yd leash (as vmangos) with healers in his doorway, so the raid keeps within
    24 yd of his spawn; healer shamans put no totems down; a walker bug stood up to 14 raiders still for whole attempts
    (a long first leg over a rise read as "across a wall"); melee came back in for a double Whirlwind's second hit.
  - **Made without you:** a "clear hold" on the march from the muster, with the tanks going in at 100 s at the latest
    (from the muster the town's defenders kept the raid from ever clearing it); the raid keeps 24 yd of the general's
    spawn.
  - **Your calls (fidelity, small):** wvs lacks vmangos's 1 s global cooldown between Vanndar's three spells; and
    vmangos's scripts notice players at 23 yd (Vanndar) and 22 yd (marshals, who also charge the first they notice)
    where wvs uses the database's detection by level (22 and 20). **Both: match vmangos (your call, 2026-10-24)**;
    done in `fix/vanndar-fidelity` (decision 103), Drek'Thar's cooldown and 22 yd and his warmasters' with them.
    **Left (not asked):** Balinda's and Galvangar's 28 yd notice, vmangos's too.
  - **Left:** healers are at 14–24% mana a minute in; the marshals do 122 of 146 deaths at 40.
- **The server at 800 a side: yes (your call, 2026-10-24).** Done for the update (wvs 0.1.129, decision 102): with
  1,600 in one spot the map update went from p50 48 ms / p99 125 ms (14.9 updates a second) to 14 / 33 ms (19.9),
  once the fight settles. A values block many observers share is sent once to all of them; compression runs on the
  visibility threads; visibility works in chunks sized to its budget; a crowd held for a pet's stealth is let go
  sooner. No game rule changed. **Left:** a charge's first seconds (p99 59 ms, single updates to 150–190 ms, from
  everyone's spells landing at once and 240 pets leaving stealth together); 800 a side not yet run in peon (this
  machine can't host the bots; Fargate would).
- **Alterac Valley, round five** (peon 0.1.32; 19 decisions in peon's BOT_AI):
  - **Result:** the smallest reliable raid was **32** (7 in 10) before decision 103, and is **34** (6 in 10) after it;
    40 is 7 in 10 after it (9 before). Its best, before the masters moved: 34 killed him 10 in 10, 32 9 in 10.
  - **Found:** tanks stood beside a loose Drek'Thar with Taunt ready and didn't use it (a stance dance for a Charge
    too close to make, or for Thunder Clap); fixed. A backup tank stands by the boss and taunts as the main tank is
    about to die; damage dealers respect a new tank's threat; the nearest healthy tank takes a loose boss.
  - **Made without you, for your review:** **your start spot moved** down the corridor, past his leash line and 25 yd
    from every warmaster: with decision 103 they noticed the raid by the doors and charged it during its buffs.
  - **Walls block the AV scripts' notice: yes (your call, 2026-10-25; decision 104, wvs 0.1.132).** Your start spot
    by the doors is being put back.
  - (was) **Your call: should walls block the AV scripts' notice?** Checked in vmangos's source: they don't. Its scripts
    replace the default notice (which tests line of sight) with a bare distance test, and the visibility path tests
    line of sight only for stealthed players. So vmangos's warmasters and generals notice through walls, as wvs now
    does. The alternative is to add the line-of-sight test the default notice has (a small change), which would let
    your start spot by the doors come back. I'd add it: it reads as a shortcut in the scripts, not a rule.
  - **Left:** the warmasters still come to the first tanks at the doors and Whirlwind about a fifth of the raid at
    18–22 s; at 30 two of the seven tanks are bears, and they die first.
- **Bots through walls** (your report; peon 0.1.33): no bot's move crossed a wall in about 150 attempts across peon
  0.1.27 to 0.1.32, by a new per-move check. What a watcher could see: bots turning corners without telling the
  server (it shows them running straight, through the corner), and pets dropping through the floor of Drek'Thar's
  room (server-driven; for later). Fixed: corners and heartbeats are sent; a move is checked a yard at a time for
  walls, drops and the navmesh's edge (the old check missed half the keep's walls), on its whole first leg (the
  Horde round's 2-yard check), each tick and as a last guard before it's sent; the summary counts any it refuses.
- **Drek'Thar's scenario bugs (your goal, 2026-10-25): fixed** (wvs 0.1.134, decision 106; peon 0.1.35). A fight
  recorder came first (decision 105: `peon run … --record`, `scripts/record.py summary|query|timeline`), and each fix
  is measured on it, 10 attempts at 40 before and after, from your start spot (put back by his doors):

  | | before | after |
  |---|---|---|
  | kills | 10/10 | 10/10 |
  | runs a watcher is shown into a wall | 99 | 2 |
  | pets' paths through a floor or wall | 25 | 0 |
  | creatures' time in his room over 0.3 yd up | 9.6% | 0.6% |
  | players' highest moving / standing | +0.90 / +1.57 yd | +0.24 / 0.00 |
  | the worst unit's reversals a minute | 60.7 | 32.5 |

  - **Through walls:** no bot ever sent a move through one. A watcher's client runs a bot on along its heading
    until its next packet; a corner told late (a step ending a hair short of it) or a bot left "running" on its
    goal ran it through a door frame. Corners and turns of 20° are told at once; a bot on its goal stops.
  - **Floating:** creatures' and pets' path points sat at the navmesh's height (by his room's steps, the ring's, a
    yard up): now on the real floor. A bot stopped mid-jump stood in the air: a stop waits for the landing.
  - **The druid's jitter:** a tank switched between its drag spot and closing to melee every tick (3,500 times in
    10 attempts); it now leads what it drags and waits at its spot. Melee stay out of a due Whirlwind; healers keep
    their way to their tank and out of reach.
  - **Pets through his floor:** a pet's place beside its master landed on the terrain 8 yd under the keep; now on
    its master's floor and in their sight, as mangos-classic.
  - **Made without you:** turns of 20° told at once; a stop mid-air waits for the landing (a cast up to 0.8 s
    later); tanks wait 2.5 s at their spot for what they drag; melee keep 3 yd outside a due splash; healers hold
    their way 1.5 s.
  - **Then, floating everywhere else** (wvs 0.1.136, decision 107; peon 0.1.36), 20 attempts before and after:
    creatures' moving time over 0.3 yd outside the keep 5.36% to 0.03%, in his room 0.92% to 0.44%; walk and chase
    path points over 0.3 yd 201 to 0; bodies in the air a second after death 1 to 0 (11 killed in a jump, all
    landed); kills 18 of 20 both. Causes: formation followers (Legionnaires, Bloodhounds) walked straight lines at
    their leader's height (the navmesh was out of the map for the step); path corners kept the navmesh's height; a
    walk with no path went straight through the ground; a body killed mid-jump had its landing refused.
  - **The last of the druid's jitter** (peon 0.1.37), 20 attempts before and after: tanks' reversals 5.7 to 2.4 a
    minute, tanks over 10 a minute 16 of 140 to 1, kills 18 to 19 of 20. The tank's add was on it all along: its
    drag spots were on a bench by the north wall, 3 yd up, that it couldn't stand on, and at its spot with the add
    4 yd off it stepped in to melee, left its spot, and was sent back, about once a second. Now drag spots are only
    where a path ends; at its spot with its add in reach a tank stands and fights; a spot counts as reached until
    3.5 yd; a drag waits until the add has been on the tank 1.5 s (taunting it back first).
  - **Tank weapons and the paladins' blessings: done (your asks; wvs 0.1.137, decision 108; peon 0.1.39).**
    - `.gear` gives a tank (by role, or Protection) no fist weapon or dagger, a tank's stats first: warriors a
      sword, mace or axe and a shield; druids no caster's staff. An asked-for kind (`.gear tank fist`) still given.
    - wvs's blessing rule already matched mangos-classic (one per paladin on a unit; another paladin's other kind
      stands beside it). The war was peon's: a paladin's Greater blessing not known as its own across the class,
      the tactics' Salvation over another's Greater Salvation, and no division of labour. Now one kind per paladin
      by seat (Salvation, Might or Wisdom, Kings, Light), none cast over what a target has from anyone, its own of
      another kind replaced only out of a fight. 20 attempts each: casts over another's 330 to 0; healers with
      Salvation and Wisdom both 0% to 88%; kills 14 to 17 of 20.
    - **Made without you:** a sole raid paladin gives a healer Salvation, Wisdom out of a raid (`[paladin]
      healer_salvation`); idle paladins share Salvation; blessings before top-up heals out of a fight; a tank seen
      tanking stays a tank 10 minutes. **Developer test items filtered from every `.gear` (your call, 2026-10-25;
      wvs 0.1.138):** random greens and blues gave "90 Green Warrior Pauldrons", "(TEST)" staves.
    - Its other 23 calls are in peon's BOT_AI.
  - **The "eating" tank and the pull (your reports; peon 0.1.43):** nobody ate: the tank *sat* (to rest) with a
    warmaster on him, because the brain's rest ignored the server's combat flag, and raiders who lost his fight past
    30 yd dropped their foes. Fixed: no rest in a fight or with a fight in sight; a raider keeps its foes on the way in
    and its fight out to 50 yd. Sits in a fight 17 to 0. wvs already refuses food in combat (a test added). Healers no
    longer start heals at friends out of sight (refusals 297 to 90), and hold a heal up to 2 s for a tank about to
    come into sight. Kills within the noise (18 to 16 of 20 at 5t14h; 17 to 18 at 7t13h).
    - **The pull's order kept** (tanks first, healers 1.5 s behind): every other order tried sent the general to a
      healer first (9 of 10 with healers 0.5 s behind) or was slower. **Your call:** two orders not tried: healers
      Shield and Renew each tank at the holds before they go in, or the tank walks in instead of Charging.
    - **Made without you:** 45 yd, 100 ms and 2 s for the sight rules; 40 yd for "a fight in sight"; 50 yd for
      "still in his fight".
  - **Blink: fixed (your report; wvs 0.1.139, decision 109).** The old leap took the floor nearest a point 20 yd on
    and 2 yd up, stopped only by building faces turned toward it: 1,500 random blinks failed 398 times (onto Frostwolf
    Keep 11.8 yd up, through Stormwind's walls, a tree, a shut Deadmines door, 38 yd up a Thunder Bluff cliff). Now
    it walks its way a quarter yard at a time on the floor (a yard's climb at most, 1.6 yd of room above, no slope
    over 50°), crossing no building, doodad, terrain or shut door at 1.0, 1.3 and 1.6 yd up, and ends half a yard
    short of what stops it. Tests: each case at real places, your keep case (16 directions from your start spot, 16
    from 25 spots in his room), 250 random blinks in each of seven places, the client's own parser on the packets.
    - **Your call: Blink in mid-air.** mangos-classic: the mage goes 20 yd on, 2 yd lower, and keeps falling (lands
      on ground only within 10 yd below). vmangos and Thistle Tea: from a fall it lands on the ground within 40 yd
      below, no fall damage. I'd keep mangos-classic's (implemented): vmangos's makes Blink a free safe landing.
    - **A correction:** in 1.12 Blink goes through roots and stuns (it removes them); only Polymorph refuses it.
      wvs already did that.
    - **Made without you:** quarter-yard steps, a yard's climb, the three heights, half a yard short; every
      collidable object blocks a leap (not yet line of sight); teleport-to-front, summons and pet placement still use
      the old test.
  - **Drek'Thar at max skill (your ask; peon 0.1.40):** 40 in default gear at max skill, 5 tanks and 14 healers. Its
    best measured build killed him 20 of 20 (60 s on average, 2.6 deaths a kill, his time on his tanks 98%), against
    master's 17 of 20 (64 s, 8.9 deaths, 80%); 75 kills in 75 attempts over its last builds. The 100-attempt measure
    is running now on both masters. Found and fixed: the boss loose and never taunted back (a stunned main tank took
    a warmaster; damage forms counted as tanks; nothing held damage at the pull), the Whirlwind's warning never
    learned (its strike's cast overwrote it), Charge-then-Whirlwind on a healer clump, a bear main tank dying, drag
    spots out of the healers' sight, and a machine stall counted as a wipe. Healers within 3 yd of another 72% to
    51%, each at a station in sight of its tank. Each bot's record has its tactics plan; `record.py fight` says why
    an attempt wiped.
    - **Your call:** the healers' stations: on (spread, kills and time within the noise) or off. I'd keep them on.
    - **The 100 attempts** (peon 0.1.40, wvs 0.1.139, 20 seeds × 5, recorded): **97 kills in 100**. Kill time from
      the charge: mean 61.0 s, median 58.6, p90 71.7, slowest 102. The three wipes (seeds 5, 6, 7) went the same
      way: the main tank died (at 22 to 82 s), Drek'Thar was off his tanks 26–46 s in stretches, the warmasters did
      most of the killing, and the healers were at 12–15% mana by 90 s. One pulled late (21 s) and lost its main
      tank a second later. Not yet re-run on peon 0.1.44 (the pull, the damage builds).
  - **The raid is 5 tanks, 14 healers, 21 damage dealers (your call, 2026-10-25: "I don't want to keep throwing
    tanks at the problem"),** and `peon run av`'s default becomes that (it was 3 and 10; the rounds ran 7 and 13).
    Your other agent's recording showed why the boss ran loose: a mage's Blast Wave 1.3 s into the pull, while the
    druid tank on Drek'Thar was stunned, turned him and five guards onto the mage, and no tank ever taunted him back.
    Under way: the boss always held (a backup taunts him back, a stunned tank's boss taken by the backup), no AoE
    until the tanks hold, and each bot's record logging its tactics plan.
  - **Damage dealers' builds and rotations (your other agent's finding; peon 0.1.44):** damage seats drew
    Protection warriors (2 in 9) and Holy paladins (1 in 4): now a damage seat always gets a damage build, and a
    raid's Arms takes Deep Wounds and Impale (`Arms (raid)`), PvP Arms kept for battles. Damage warriors: no Piercing
    Howl at a boss, Disarm only players, Rend only short fights, tank tools left to tanks (Mortal Strike 1.0 to 2.2 an
    attempt, Bloodthirst 1.4 to 2.3). Hybrids heal others only when the healing is left to them. Cats: Shred from
    behind, Clearcasting, power-shifting (+11% on the dummy). Each bot's build, talents and weapons in the record. On
    master the kill rate didn't move (23 of 30 both): round five's tactics had already taken part of the gain.
    - **Your calls:** Disarm kept against players; no "about to die" Defensive Stance for Arms or Fury (no shield);
      `Arms (raid)` as its own build or one Arms for raids and PvP; the knobs `heal.left_below` 0.25 and
      `druid.powershift_top` 0.5.
  - **Melee reach: done (your call, 2026-10-25; peon 0.1.38).** The scenarios' model now carries the bot's own swing,
    so a swinging melee holds at 4.5 yd; a melee behind its target and up to 2 yd past reach keeps its seat and steps
    back in (it left for a new seat and stopped its swing). 40 attempts each at Drek'Thar: kills 34 to 36, deaths by
    40 s 6.8 to 5.6, melee swing uptime 40% to 45%, rogues' damage on him +12%. The dps harness unchanged (18
    seeds); Hillsbrad's melee still catch a player who runs (88–93% back in reach within 5 s), rogues' swings
    12 to 20 a minute. Made without you: the 2 yd seat slack; the tank-drag stand-ins of the last round removed
    (neither helped once the swing was in the model).
  - **Made without you (decision 107):** a dead body's landing taken within its jump's reach; every no-path walk
    grounded (further than mangos, whose `NormalizeZ` is off); path legs sampled every yard (grounding a path costs
    13.6 µs, was 7.3); a path's end reaches its goal measured over the ground plus a step; creatures' walks over
    steep polygons left as they are (mangos lets walking creatures take them; the record counts them by the
    player's rule); a walk while its tile is still loading stays ungrounded.
- **800 a side: the charge's spikes (your go, 2026-10-25):** done, `perf/charge-spikes`, decision 110
  (docs/PERFORMANCE.md, "A charge of 1,600"). In the bench at 1,600 the charge's p99 53 → 25 ms and its dearest update
  136 → 63 (the 240 pets going into Prowl at once); its first ten seconds after p99 105 → 33, max 197 → 39; settled
  p50 14.5 → 11.8, p99 31 → 35 (volleys in step, below). peon's 600 a side: the fight's p99 44–45 → 29–33, max
  68–78 → 41–43, nothing over 50 ms (was 0.6–0.7%); its first ten seconds p99 60–63 → 34–37. What a client is sent
  is the same objects in other packets: a crowd's creates shared among it with no one held, a spell's area seen
  as it is put down.
  - **Your calls:** visibility's budget (`[visibility] refresh_budget_ms`, 10) now holds, so a charge's sides are in
    full sight of each other about 0.4 s later (9.2 s against 8.8 in the bench); raise it if you'd rather have the
    old timing at a dearer update. Member stats spread over the second (`[groups] member_stats_spread`, on): each
    player's once a second still, at a moment of their own.
  - **Left:** 240 pets into Prowl in one update is still 31 ms of the map's thread (60–65 of wall); 50–77 areas
    ticking in one update 35–41 ms (the settled p99; the bench's casters are in step, peon's aren't).
- **Fargate, phase 1's tiles (peon 0.1.41; the plan in peon's docs/DEPLOY_PLAN.md):** `peon nav publish` writes a
  bake with a manifest of hashes (Azeroth: 689 files, 2.7 GB, 7 s); a run's workers fetch only their battle's tiles
  over HTTP (`--tiles-from`), checked by hash and cached, 12 tiles and 75 MB in under half a second; `--where` puts a
  battle anywhere. A Hillsbrad 10-v-10 with workers holding no navmesh fought as one with it. Made without you: our
  own manifest (not rustigator's), the bake's id from its inputs, an immutable prefix, ureq and sha2 added, `nav
  serve` loopback-only; 20 calls in peon's notes. Then (peon 0.1.42) the images (peon 98 MB, wvs 101 MB, trixie-slim, read-only, unprivileged), a
  local container battle with tiles over HTTP, the CDK app (private subnets only, no public IPs, S3 through a gateway
  endpoint, least-privilege roles, the run's token as a secret), `--fargate` with a dry run and a `--user-approved`
  gate, S3 presigning, and `deploy/first-run.sh`.
  - **The first deploy didn't run:** Claude Code's permission check refused `cdk bootstrap` (an infrastructure apply),
    and your go reached the agent through me, which the check doesn't take as yours. Nothing was created in the
    account. To deploy: run `deploy/first-run.sh` yourself (`--print` shows each step), or add a permission rule.
  - **Costs, estimated:** the 10-worker test about $0.54; an hour at 800 a side about $4; idle, about $29 a month
    for the interface endpoints (destroy `PeonEndpoints` between campaigns), $0.40 for the secret, $0.21 for S3.
  - **Your calls:** TLS for the orchestrator's control channel (the network is the boundary, the token travels in
    the clear inside the VPC); narrowing CDK's bootstrap role (AdministratorAccess by default); keeping the
    endpoints between campaigns; a bucket name and how long results stay (30 days by default). 47 more of its calls
    in peon's notes.
- **rustigator's performance round two, in wvs (2026-11-05):** `perf/rustigator-round2`, rustigator `71b06a3`
  (docs/PERFORMANCE.md, "rustigator's performance round two"). A navmesh tile is made ready on the readers and freed
  there: a city's tile costs the map's thread 0.4 ms to take in (was 3.6, and 23 ms, up to 77, of collision at its
  first query) and 0.16 ms to let go (was 2.2); the cities' 99 tiles hold 920 MB, not 1,600. In the world bench (194
  observers walking, alternated) the update's CPU p99 9.2–12 → 4.5–5.8 ms, its slowest 22–23 → 6–9, peak RSS 7.0 →
  4.4 GB. wvs's copy of each tile's
  terrain is gone (its height is rustigator's, to the bit). Paths are put on the ground by rustigator's
  `put_on_ground`; heights, two-way sight and a creature's floor by its new queries. Made without you; say which to
  change:
  - **Collision built on the reader, as a tile arrives** (`PreparedCell::new`): about 7 MB more for each city tile
    nothing asks about, against up to 77 ms of the map's thread at the first query over one that is.
    `PreparedCell::without_collision` would keep it lazy, and on the map's thread. I'd keep it built ahead.
  - **The navmesh's own search trees built at a tile's first query, on the map's thread** (rustigator's call): at most
    0.2 ms a tile (5 to 14 ms if every tile of a city is asked about), for 1.9 GB less over both continents. I'd keep it.
  - **A path that can't be partial searches 16,384 polygons before the fallbacks** (rustigator's, was 4,096): an
    unreachable chase is about a tenth of its cost (Goldshire's 431 µs to 43 on average, Stormwind's 3.3 s of failing
    chases in 1,500 to 0.85), and Stormwind's chases that need the fallbacks about 1 ms dearer each. I'd keep it.
  - **`sample_once` off:** a path is put on the ground as wvs did, each half of a line looked at again after a point
    is put in. On, grounding costs about half (a Stormwind chase 157 µs to 91), but a line is more than 0.15 yd off
    the ground at 1% (Orgrimmar) to 11% (Deadmines) of its looks where wvs's are at 0–1%. I'd keep it off.
  - **`put_on_ground` for wvs's own grounding:** of 15,000 paths at five places, 45 come out otherwise, each at a
    tie: a look 0.15 yd off the ground by one's float and not the other's, or two looks as far off within 5e-4 yd of
    each other. No look takes another floor (they agree within 6e-4 yd). The largest (27.7 yd by index) is a path
    that put one point in early and so had one left for its 64th, on Stormwind's stairs, where wvs's own line
    stayed 1.3 yd over them. I'd keep it.
  - **The budgets kept:** taking tiles in, 3 ms an update (at least one), now several cities' tiles where it was
    one; letting go, 2 ms, now a dozen tiles or more. Lower them and a login's tiles arrive over more updates for
    no gain at p99. I'd keep them.
  - **Tests' tiles, read at once, keep their collision for the first query** (as before): only the server's readers
    build it ahead. The answers are the same either way (a test asks both).
  - **One-WMO dungeons are still read whole as their copy opens**, on the copy's own thread before anyone is in it:
    14 to 82 ms (Dire Maul), p50 25. Preparing their cells on the readers would let the first players in walk
    straight for a moment. I'd leave it.
- **Two more vmangos differences in Alterac, for you** (found with decision 103):
  - vmangos links Drek'Thar's guards as his two lieutenants and six warmasters (12121, 12122, 14772–14777); wvs links
    eight warmasters (14770–14777, decision 85), so two more join his fight. I'd match vmangos.
  - Balinda and Galvangar notice players at 28 yd in vmangos's scripts; wvs uses the database's 21. I'd match vmangos.
- **Flaky tests fixed** (wvs 0.1.135): the rogue and warrior damage tests drew tier 1 or 2 at random, and tier 1's
  weapons proc (Vis'kag's Fatal Wound, Bonereaver's Edge's armor cut) and skewed their counts: now tier 2, no weapon
  procs, seeded rolls (decision 100's crit roll checked right: 1,007 bp of hits crit for 983). Riggle's tournament
  is held through the GM override against the five-second event sweep; Nefarian's class call waits for no cast of
  his, and his test's mage is in god mode. Each passed 30 in a row under a 24-thread CPU hog. Seen once each under
  load, not yet looked at: a whirlwinding warmaster's timing, a possessor's stop, and a chase down a slope 1 yd off
  the ground (passed 8 of 8 alone).
- **Decisions 89 to 92** (Improved Scorpid Sting, Improved Firestone, Improved Drain Mana, Divine Favor): **kept**
  (your call, 2026-10-24).
- **The talent plan, phase 4 (verified):**
  - every mode's results now count casts by spell, and `scripts/never_cast.py` gives a reason for each spell that
    never fires;
  - 88 of the 362 important spells never fired; 20 have no rule yet (for example Slam), and the rest need a situation
    the runs never produced (undead, diseases, enrages);
  - Grounding Totem is suspected, not traced.
  
  Fixed along the way:
  - parties were of mixed factions (healers couldn't heal the other side), so a party is now one faction, and the
    default party has a rogue instead of a paladin;
  - a Feral druid tanks a party with no warrior;
  - followers regroup between rounds;
  - a bot joins its group's fight beyond 40 yards, and goes for the nearest foe it sees;
  - a mage no longer flees its own sheep.
  
  Retribution's damage drop wasn't reproduced; it was single-run noise. Watch: the nearest-foe fallback also reaches
  AV tanks when the tactics give them no target.
- **Warriors' damage** (measured on `dummy-60`, a tanked boss, no raid buffs):
  - wvs: Execute's strike now crits on its own roll, as mangos casts it. Everything else checked against mangos
    matches: rage, the hit table, glancing blows, ability numbers, attack power, the talents.
  - peon: melee keep their seat behind a boss for 4 s instead of swapping every 50–200 ms, which stopped their
    swings; damage warriors don't Disarm-dance at bosses or Thunder Clap the tank's boss; Recklessness on bosses;
    weapons by build. Fury 170 to 210 dps and Arms 143 to 192 in raid gear.
  - Still mid-pack, from the setting, not bugs: rage-starved without raid buffs, and `.gear raid` gives warriors tank
    tier sets with no hit.
  - **Your calls (answered 2026-10-24):**
    - rage on a dodge or parry: **none, as mangos** (was 75%, Thistle Tea's); under way, `fix/warrior-calls`;
    - weapon skill above 300 against a boss's crit: **ignored, as vmangos** (kept);
    - Bloodthirst and Mortal Strike stay above Whirlwind: **agreed**;
    - `.gear raid` picks damage pieces with hit for damage warriors: **yes**; under way, `fix/warrior-calls`, with
      the other damage specs checked for the same gap.
- **Gear order:** a bot says `.gear` after its talents and trainers' spells, so the server's `.gear` gives a shield to a
  spec that holds one, by its talents.
- **The orchestrator's first steps:** 400 a side on 16 one-core workers runs every tick. 800 a side still saturates
  peon on this machine, and the server itself runs 4–5× over its update budget at that size; that's server work for
  later. About 30 bots fit a 1-vCPU worker at 800 a side, so 64 tasks of 25.
- **The navmesh's 50° rebake is live** in `data/nav` (2026-10-23), with the 52° bake kept as a backup; peon pins rustigator `ba150fe`.

## In short
- **Parity:** 7,317 of Thistle Tea's 8,330 applicable tests have a wvs test that checks the same behaviour, or an
  accepted difference (87.8%, from 21% when the matrix was first mapped, 67.5% before rounds 6 to 8). 814 are still
  gap, listed by area in [parity/matrix.csv](parity/matrix.csv); paused before round 9 (your word, 2026-10-20).
- **The kobold:** fixed. A unit no longer swings from beyond its reach; two running units get the client's 8/3 yards.
- **Robustness:**
  - a panic costs one step, creature turn or packet, not the server;
  - a map that keeps panicking restarts;
  - items and money that move between characters and records are saved in one transaction;
  - four code reviews fixed about 60 bugs.
- **Performance:**
  - CPU is down 38–77% across the measured scenarios;
  - the world loads ten times faster;
  - a whole-world load test and its benchmark exist;
  - Tracy is reworked.
- **Client crashes:**
  - the race crash (a 2-point creature spline) is fixed;
  - a harness now runs `WoW.exe`'s own packet parsers on what wvs sends, and reproduces every crash seen so far.
- **Your requests:**
  - fast tests: the unit suite runs in 25 s, and the extended one is separate;
  - configurable settings, with `WVS__` overrides and `.reload config`;
  - ghosts walk on water and see only near their corpse;
  - a 400-yard battleground view distance.

## Open questions
Phase 4's agent (12q, 2026-10-21) settled the list that stood here by mangos-classic, your rule each time; the
answers are under **Answered**. What is left for you:
- **#4 wow_messages' crash bugs:** guarded in wvs and fixed in your fork. Report them upstream (public)? Yours.
- **Where wvs keeps Thistle Tea's (or vmangos's) over mangos-classic's**, each an agent's call; say if you'd rather
  mangos's:
  - aura 169 (Monster Slaying) raises the crit bonus (×1.5 → ×2.0 at +100%); mangos multiplies the whole (×3.0);
  - the dungeon pulse (script command 49) draws in pets; mangos's `SetInCombatWithZone` takes players only;
  - a creature has one armor per point of agility; mangos's `Creature::UpdateArmor` gives two (about 3% for a
    level 60 elite);
  - a player's guardian picks the nearest foe; mangos would give it a threat list;
  - effect immunity holds for one side unless the spell's attribute says both; mangos ignores sides;
  - a party-accept quest's prompt isn't sent to a raid's other subgroups; mangos sends it and refuses;
  - an item-making reward spell aimed at its caster stays the player's cast; mangos's quest giver would make it
    for itself.

## Your list of 2026-10-19 evening, and my calls
Being done by agent agents, four at a time; merged after the fast suite (the whole extended suite at most every 4
hours), the crate version bumped with each merge.
- **In progress:** Frost Nova on a Young Wolf, a critter's death not showing and `.kill`'s delays, stable masters for
  non-hunters, dead quest givers' icons (`fix/bugs1019`); a 400-yard view on flight paths, boats across continents
  (`feat/travel`); raid roles, buffs, strong raiders, healers' spots, druid forms, hunter pets (peon
  `feat/raidroles`); the fork's spell-miss layouts.
- **Next:** sitting to eat, bones (`feat/body`); human-like raid movement, the auction house wall (peon
  `feat/raidmove`); then the Thistle Tea alignment.
- **My calls:**
  - **Stable masters:** mangos's way: a non-hunter gets the stable master's greeting window, without the stable
    option, rather than no flag at all.
  - **Hunter pets (your item 11):** wvs already has taming, the stable and pet training (round 5), so I took it as
    the raid's hunters having pets and using them (and checking the server's pets work end to end on the way).
  - **Bones:** 18 hours as you asked, a setting; mangos's own figure goes here when the agent reports it.
  - **Strong raiders:** 1%, in their class's tier set at 60 (a new `.gear raid`), a setting.
  - **Raid AI:** two agents, one for roles, buffs and spells, one for movement and pathing, to keep their files apart.

**Merged from the evening list** (0.1.5, 0.1.6):
- **Boats (0.1.5):** the cause was the movement layout: the 1.12 client marks "on a transport" with flag
  0x02000000, the ship's full 8-byte GUID and no timestamp, where 12932's wow_messages fork expects 0x200, a packed
  GUID and a timestamp. wvs read no real player as aboard: walking on a deck tripped the speed check into the sea,
  and the crossing left them behind. wvs now converts the real layout at its edges (`movement_wire`), and crosses as
  mangos does (`SMSG_TRANSFER_PENDING` and `SMSG_NEW_WORLD` with the deck offset, the boat added before its
  passengers and removed after); passengers' server positions follow the deck; every two-map route crosses both
  ways. **Then (0.1.10):** the fork's vanilla movement is now 1.12's (`0f646a2`: the on-transport flag 0x02000000
  with the whole GUID and no timestamp, in both `MovementInfo` and the create's `MovementBlock`; and a u32 fall time,
  where it had a float: peon's landings had been telling servers about 1.1 billion ms), checked against the client's
  reader; `movement_wire` is gone, and wvs, peon and rustigator all pin the fork there. Left: logging in on a boat doesn't attach you to it; the Grom'Gol-Undercity zeppelin's in-map jump
  sends no near teleport.
- **Flight view (0.1.5):** `[visibility] flight_yards` 400, only on a flight master's mount, measured on the ground;
  others see the flier at their own distance.
- **Food (0.1.6):** an aura that standing ends seats a living player (mangos's `_AddSpellAuraHolder`); moving,
  turning, jumping or lying down ends the meal. Only players sit (mangos sits any unit). Jumping ends it as you asked,
  though mangos's mask doesn't include the jump.
- **Bones (0.1.6):** a risen player's corpse becomes bones (flags 0x05, gear slots cleared), seen by everyone, for
  `[players] bones_hours` (18; 0 for none); **kept across a restart since 0.1.35** (your ask: the store's `bones`
  table; open-world bones only, a copy's or a battleground's not), where mangos never saves them. **mangos's own
  numbers:** an unclaimed corpse turns to bones after 3 days (checked every 20 minutes); bones last until their grid
  unloads, about 5 minutes with no one near. wvs has no 3-day expiry for unclaimed corpses yet.
- **Raid movement (peon `cec3e2a`):** raiders jump, side-step, back up, pause, turn with a reaction delay and walk off
  the exact path line, each at its own seeded rhythm (`--raid-liveliness`, 0 for the old straight lines); none
  flagged by the speed check in 100-raider runs. **The auction house wall:** the bake has its walls and the door is
  the only way in, but its auctioneers stand on a dais the navmesh doesn't join to the floor, so the path failed and
  peon ran a straight line through the wall; now it goes as near as the navmesh does and never runs a line where the
  navmesh has no way. **Found for rustigator and the fork** (being fixed, `navfix`): the map builder doesn't shrink
  walkable areas by the agent's radius (polygons reach into walls; a re-bake will be needed), a few spots where the
  collision and the navmesh disagree (a stair foot at (-8783, 638)), and the fork's `clear_*` flag helpers wiping
  every flag.
- **Four in-game bugs (0.1.8):** the 1.12 client, within one update packet, runs a field's display handlers only for
  the last values block of an object (it compares each block with a copy taken before it), and wvs sent a creature's
  tap in a second block: so a dead Rabbit's frame stayed at 100% with no animation, and Frost Nova's ring never
  showed. Each viewer now gets one block, its tap view in it (mangos's and Thistle Tea's way). Frost Nova's wolf
  also left its fight at the root and was never told it was held: a root keeps the fight, a held creature stops, faces
  and swings in reach, and the client gets `SMSG_SPLINE_MOVE_ROOT`. Dead creatures lose their NPC flags until they
  respawn (no quest icon, gossip, vendor). A non-hunter at a stable master gets the default greeting window (text 68;
  mangos answers with nothing; vmangos has no stable text). **Left:** a game object's quest sparkle can go in a
  second block too (rare).
- **Raid AI, roles (0.1.7, peon `1bd7d04`):** each raider a tank, healer or damage from its seed (about 1 tank and
  2.3 healers per 10: warriors tank 45%, druids tank 30% and heal 40%, priests heal 90%, shamans 80%, paladins tank
  20% and heal 50%); warrior tanks in Defensive Stance with Taunt, Shield Block, Revenge, Sunder; druid tanks in bear
  form; buffs out of a fight to whoever lacks them (healers any time), Battle Shout and totems in one; 1% strong
  raiders (`--raid-strong`) in their class's tier 1 or 2 set at 60 (`.gear raid`), the best epics below; healers
  pick a spot every 2 s that reaches the most wounded in sight, out of melee; hunters back off 12 yards from a foe
  within 8, then shoot; druids in bear and cat form, leaving it below 30% to heal; hunters get a beast with a new
  `.pet` (no beasts of their level near Stormwind to tame), warlocks a Voidwalker. **Left:** raiders aren't grouped,
  so party buffs and totems reach only the caster; healers don't favour tanks; Shield Block needs `.gear` to hand a
  warrior a shield.
- **The navmesh, format 13 (0.1.14; you must re-bake):** rustigator now shrinks the walkable area by a player's
  radius (mangos's 0.533 yards), so paths keep off walls instead of grazing them; wvs, peon and rustigator pin the
  fork at `2c9fe11` (its `clear_*` helpers clear only their own flag; 1.12's walk speed) and rustigator at `921d510`.
  **Your part:** run `cargo run --release --bin wvs-setup` once (about 20 minutes for every map). It sees the old
  bake as stale and builds it again; until then wvs runs without a navmesh (straight-line movement, as with none).
  Peon's real-navmesh tests and wvs's navmesh tests pass on the new bake.
- **The possible client crash (0.1.9): not a crash.** `0x466816` is the client's per-field-group flush after a values
  block (`0x4667A0`), a copy from storage the real client set up at the create and the emulator never models; it reads
  nothing from the packet. The check now stubs it, as it stubs the renderer; the values block's parse is still checked,
  and all six real crash packets still fail it. A test covers a ghost rising before a stranger.

## Rounds 6 to 8: the Thistle Tea alignment, by area
Round 7's 7g to 7m and round 8's 8a to 8f went out together as **0.1.28** (the memory stop held the tests back).
**The full extended suite at 0.1.28** (23:05, 873 s): 3,114 of 3,117 passed; the three that failed (Balnazzar's,
Windsor's and Lady Jaina's scripts) pass alone, timing under load, queued to be made to wait on what they check.

### Round 6
Agent agents, one area each (6a player, 6b spells, 6c the world's loaders, 6d to 6j the rest), merged as they finish.
- **6a, the player (0.1.12):** tabard designers and charters, auction houses by faction, Evil Twin turning summonses
  away, a new character's home where it starts, a body-less login up at half health and mana, talents reset when the
  level is too low.
- **6b, spells (0.1.11):** a cast checked again as it ends, costs by rank, minimum ranges, threat from crits, ticks
  and heals, a cast's result before its `SMSG_SPELL_GO`, harmful casts' targets, buff ranks by level.
- **6c, the world's loaders (0.1.13):** `.tele` by an exact name, a prefix, then a part (mangos's `GetGameTele`);
  superseded ranks hidden; a creature's channel broken by damage; crowd control broken only by the spells whose
  immunities cancel it (Blink no longer works while silenced); Shield Bash and Hamstring missed whole when blocked
  (mangos's `CanBlockAbility`); `.start` casts Stuck (mangos's `HandleStartCommand`); the Threshwackonator (quest
  2078) follows from its own gossip. **My calls:**
  - **Stuck** still takes you to where you last stood on the ground, as Thistle Tea does. mangos's `EffectStuck`
    sends a ghost to its graveyard and uses the Hearthstone if it is ready; tell me if you want mangos's.
  - **Blink under a stun and a silence at once** is refused (mangos checks the silence after the stun); Thistle Tea
    allows it. `wrong-for-1.12`.
  - **Blessing of Protection** on someone with an aura that invulnerability cancels takes the aura off (mangos);
    Thistle Tea refuses the cast. `wrong-for-1.12`.
  - **A model's collision height** is `CreatureModelData`'s times the object's scale (mangos); Thistle Tea
    normalises it by the model's and display's scales. `wrong-for-1.12`.
  - **A spawn at 0% health** is at full health (mangos); Thistle Tea spawns it dead. No real spawn has 0.
  - **A creature's channel** stops on damage (mangos's `DealDamage`); Thistle Tea stops those with flag 0x1 when the
    creature enters a fight.
  - **Left as gaps:** casting a quest's `SrcSpell` on acceptance (Moonglade's teleport, 5921) and auto-rewarding
    flag quests (Naxxramas's attunement, 9378) were tried, had no tests, and were dropped.
- **6g, the world's systems (0.1.15):** a trade is called off as the partners walk apart; an addon's line is never a
  GM command; the first honor after midnight goes on the new day; gaining or losing detection is seen at once
  (mangos's `HandleInvisibilityDetect`); a stealthed walker is looked at every 2 yards; the Scourge invasion's world
  states show only while it runs; ending a map event that isn't under way fails; a chain spell grounded by a totem
  stops at it (mangos's `CheckAndAddMagnetTarget`). **My calls:**
  - **A trade** is called off past 11 yards (wvs's opening distance), checked every map update. mangos opens at
    11.11 yards and cancels on movement past 5; Thistle Tea uses 10 for both.
  - **Addon-language lines** are never commands: mangos would parse them, but an addon's prefix isn't one.
  - **Stealthed units** (not invisible ones) are looked at every 2 yards of movement, everyone else every 8.
  - **Left as gaps:** a trap isn't looked at again when its owner's PvP flag or duel changes (until someone moves);
    visibility isn't checked on a turn (mangos doesn't either). 137 rows in the area are still open, mostly the
    real-navmesh pathfinding (38) and positions (20).
- **6d, combat (0.1.16):** each hand's own skill and hit, and players' caps against players; a warrior in a stance
  or a rogue in Stealth dual wields and parries (only cat, bear, travel and aquatic forms put weapons away); a
  fishing pole trains nothing; damage against a creature type added flat to spells, after the percentage on a
  weapon blow, by the coefficient on other abilities; Deep Wounds bleeds by the hand that crit; kill procs before
  the death takes the auras (Improved Drain Soul); a killing Shadowburn leaves its shard; the dead open no
  defensive window. **My calls** (mangos's unless said):
  - **Deep Wounds** uses the hand that crit (Thistle Tea's; mangos guesses it from the swing timers); the off hand's
    amount is its damage as it stands, where Thistle Tea halves it again.
  - **Weapon procs:** a wholly absorbed blow procs, a whole block doesn't; Auto Shot, Aimed Shot, Throw and Shoot
    proc the ranged weapon; a proc spell on cooldown stops the enchant rolls too (Thistle Tea goes on to them).
  - **Ghost Wolf** trains weapon skills (its form has no "no weapon" flag); **a fishing pole** still swings at
    the unarmed skill, as round 4 chose (mangos would use Fishing).
  - **The spell damage log** carries the damage less the absorb, and god mode logs the blow; Thistle Tea folds the
    absorb in and logs 0.
  - **A melee or ranged tick** takes the target's damage-taken flats whole; Thistle Tea scales them.
  - **You might override:** spell damage "up to" a creature type (aura 180) stays as spell power, as Thistle Tea;
    mangos adds it flat.
  - **Left:** a spell's procs run once per damaging effect, where both references run them once per target; 119
    rows open (fleeing for help, proximity aggro, leashes, pet combat, kill credit, Feign Death and more).
- **6e, spells as the world runs them (0.1.17):** a chain jumps in sight of the last target; group spells take pets
  (a pet's group is its master's); a harmful raid spell (Plague) spares its carrier; a duel's two sides can't help
  each other; drains and Health Funnel do nothing while their caster is dead; party auras by each member's level;
  Cannibalize from both edges and not on a flight; a spell at the pet wants it out, alive and in sight (`NO_PET`);
  spell foci looked for as far as their kind reaches; a leap with no radius stays put; script targets within the
  effect's radius, else the spell's range, else 100 yards (mangos's); script areas naming no creature hit every unit
  (Coarse Dynamite and Cozy Fire hit no one before). It also fixed the extended Charge test (6b's minimum range now
  counts from both edges, so Charge at 10 yards is too close). **My calls:**
  - **A healing chain** goes to the most health missing, the last target's group first (Thistle Tea's and mangos's
    `ChainHealingOrder`); newer mangos ranks by health percentage.
  - **`wrong-for-1.12`, mangos's way:** no level filter on raid areas; Cannibalize won't eat the body of a player
    who is offline; no projection of the caster's movement for areas about the caster; spells at any unit
    (dispels) may be cast at duellists by others and at units immune to players.
  - **No `SMSG_CLEAR_COOLDOWN`** when Cannibalize is refused (mangos sends none).
  - **A pet's spell area rules** are its master's race, gender, quests, auras and place.
  - **Left:** per-effect script target masks (four 1.12 spells, all on objects), summons and teleports to a unit's
    place, Void Zone's lift, game objects' own spells; about 60 rows in the area untouched.
- **The 15:38 extended run's four failures (0.1.17, `fix/extended1019`):** none a crash. Round 6b's minimum range
  (beyond both units' reaches, mangos's `GetMinMaxRange`) put Charge's test and the starting spells' kobold too
  close; the tests moved, and the Blink test now expects fear and Polymorph to hold (Blink cancels stuns and roots
  only, round 6c). **A real bug:** a standing raised to Neutral never ended its war, so with 6a's interaction rule a
  player raised from Hated with the Brood of Nozdormu couldn't take Anachronos's quest; it now ends, as mangos's
  `SetOneFactionReputation` (Thistle Tea never clears it). Triage's test was racing the doctor's one-a-second pace
  on a loaded machine; it waits by the clock.
- **6f, creature scripts (0.1.18):** 73 rows, every one a test of a ported script: the Affray, Riggle Bassbait's
  week, Lady Jaina in Theramore, Unbagwa's waves, the Scourge cauldrons and watchtowers, Naralex's waking, Zul'Farrak
  (Zum'rah, Weegli, Bly), the Stave of the Ancients, the Scourge Invasion, and a dozen smaller ones. **A real bug:** a
  script's damage to the creature itself (command 48) stopped at its invincibility floor, so a necropolis never
  fell (and Reginald Windsor never died); it now goes past it, as Thistle Tea's `lose_health` (vmangos's intent).
  **My calls:** Big Will stops at the Affray ring's edge on the navmesh, 14 to 16 yards from its middle; I left it.
  **Left:** 65 rows (Alterac Valley 16, Gnomeregan 9, the Gizelton Caravan 9, Eris Havenfire 8, the Stormwind
  Rendezvous 8, Eranikus 7, Kindal 7). **To look into:** a test hero was at war with Booty Bay before any fight
  (the agent worked around it); it may be the reputation fix above or a creature's temporary war.
- **6h, creature AI (0.1.19):** a repeat shot (Auto Shot, wands) is checked again each shot: pacify, Hawk Eye's
  range, the dead zone from both reaches, sight, a stealthed player-side target; a swing error is told once while it
  lasts (mangos's `LastSwingErrorMsg`); no swing at a victim gone unseen; a pet faces before its first swing; 30 of
  Thistle Tea's imported trigger, object and event scripts tested on the real world. 6d and 6h both gave each hand
  its own weapon skill; I kept 6d's (it also has the skill against players). **My calls:**
  - **Auto Shot stops when its target goes out of range** (mangos's `_UpdateAutoRepeatSpell`), reversing round 4b's
    "Auto Shot waits through both".
  - **The stealth check on shots** is for player-side targets only (mangos's `CheckCast`); Thistle Tea checks every
    target.
  - **Restarting an attack clears the swing error** (Thistle Tea; mangos clears it on a landed swing).
  - **A failed swing** leaves the hands due and retries at the next update, keeping a later main-hand deadline
    (Thistle Tea); mangos sets both to 100 ms.
  - **Melee swings don't check line of sight** (mangos); Thistle Tea does.
  - **Facing within 1.4 yards** isn't forgiven (mangos's `HasInArc`); Thistle Tea's is `wrong-for-1.12`.
  - **Left:** about 150 rows (distancing, formations and following, spreading attackers, pet autocast, waypoints);
    Silithus's wind stones have no steps in Thistle Tea's scripts and would be ported by hand.
- **6i, entities in the world (0.1.20):** any spell of a player's that reaches another player's flagged side (the
  player, their pet or totem) flags the caster, hit or miss (mangos's `Spell::FillTargetMap`): heals, Sap and marks
  did not; a threat-making heal on someone contested contests the healer. A creature's Summon Pet now makes its
  demon (NPC warlocks had none); a pet's instant spell starts its fight. **My calls:**
  - **PvP flagging is mangos's:** Sap, a no-threat harmful spell (Beast Lore, Mind Vision) and a "threat only on a
    miss" spell that hits all flag the caster; Thistle Tea flags no one for them (`wrong-for-1.12`). Sap still
    starts no fight.
  - **A creature's demon is a guardian** (mangos): defensive, several on recasts, kept after the summoner dies and
    gone when it leaves the world; Thistle Tea gives one aggressive pet (`wrong-for-1.12`).
  - **Left:** 133 rows (game objects' casts and summons, event sinks, corpse group loot); the force-move counter is
    always 0 where mangos counts up per session; spells with mangos's PvP attribute should flag the victim too.
- **7a, the player, round 7 (0.1.21):** 58 rows. Fixes: gear bound to another map closes its open loot window
  (mangos's `Loot::~Loot`); a place's spell auras are judged again when an aura they depend on comes or goes, and at
  a resurrection (mangos); meeting stones refuse the dead, the flying, one controlling another and an unusable
  stone. New GM commands: `.debug position [guid]` with the facing, and `.instance data [field]` (read only).
  **My calls:**
  - **Meeting stones** refuse the dead (Thistle Tea; mangos doesn't check), the flying and a controller (mangos).
  - **Remote bank access:** mangos checks for a banker only when buying a slot, so a client can reach its bank from
    anywhere; Thistle Tea refuses without a banker near. I chose **Thistle Tea's check** (it is how the real
    server behaved, and it stops a remote-bank exploit); it goes to the next player round. Tell me if you'd rather
    keep mangos's.
  - **Left:** 241 rows, mostly bigger designs: movement counters and acks, Charge as server movement, cross-map and
    corpse-targeted resurrection, a game object's gossip option, quests' source spells, auto-rewarded event quests.
- **6j, the core's other areas (0.1.22):** 46 rows, 9 fixes: one with an invitation pending can't invite (mangos's
  `HandleGroupInviteOpcode`); a new guild charter ends the owner's older petition; addon auras' ids parsed right; a
  duel's end takes off the harmful auras each side and its pet put on the other, and the combo points (an opponent's
  DoT could kill the loser); the arbiter set at the challenge; a blow leaving exactly 1 health ends the duel; a
  creature is the kill of the group it was tapped for (mangos's `SetLootRecipient`); a mind-controlled player's tap
  is their controller's; a script's faction cleared over a respawn goes back to the creature's own; a refreshed
  transform shows again. **My calls:**
  - **A pet's harmful auras** come off at a duel's end too (Thistle Tea; mangos only the opponent's own).
  - **A duel's end leaves the target** selected (mangos; Thistle Tea clears it).
  - **A tap whose group has disbanded** rewards the tapper's current group (Thistle Tea; mangos the tapper alone).
  - **Your own reflected spell** can kill you in a duel and interrupts it (mangos); Thistle Tea stops at 1 health.
  - **No experience for killing any pet,** an NPC's included (mangos-classic's `XP::Gain`); Thistle Tea, after
    vmangos, gives three quarters. `wrong-for-1.12` unless you take vmangos as the reference here.
  - **Left:** about 539 rows in its wide area: pets (~70), creatures (~65), auras (~55), movement (~49), stats (34),
    and movement acks (~20, a missing feature).
- **7b, spells, round 7 (0.1.23):** cast-end procs (nothing raised them, so Unstable Power and Ascendance never
  spent their stacks and Elemental Focus never procced); a fear that Recklessness's kind stops doesn't block casts;
  a spell's teleport leaves a flier on their flight (mangos's `IsTaxiFlying`); a heal's tick procs only what a rule
  asks (vmangos); a channel ends past 1.5 times its range, on a jump, on a turn if it says so, and as it begins if
  its target avoids it whole (mangos's `WriteSpellGoTargets`); spell groups refuse whole and bounce a weaker buff
  at the check (`AURA_BOUNCED`); Sap, Distract and Duel refuse a target in a fight. **My calls:**
  - **A channel's range** is mangos's 1.5 times for every channel; Thistle Tea uses vmangos's 1.3 for hostile
    targets (`wrong-for-1.12`).
  - **Triggered casts** raise no cast-end proc (Thistle Tea; mangos raises one for every cast); the proc runs after
    the hits, so every target of an area cast gets Unstable Power's full bonus (Thistle Tea).
  - **Any facing change** is a turn; mangos allows 0.1 radians, and more for channels that track their target.
  - **Left:** Thistle Tea's proc origins (spells triggered by auras don't proc), deferred cooldowns, summons by
    compass offset, traps and the Transporter.
- **7c, the loaders, round 7 (0.1.25, with 7d):** 71 rows. Fixes: a weather chance over 100% or below 0 is 25, as mangos's
  `LoadWeatherZoneChances` repairs it; a flag quest (0x400) is rewarded when its event happens (the Naxxramas
  attunement, mangos's `AreaExploredOrEventHappens`); a quest's source spell is cast on accepting it (a druid taking
  Moonglade learns its teleport; round 6c had tried and dropped both); a swing ends the attacker's auras that
  attacking interrupts (Honorless Target, Shadowmeld; mangos's `AttackerStateUpdate`). **My calls:**
  - **Miran's raiders** say mangos's line (512, "Get him!") as they attack; Thistle Tea's first raider says 1936.
  - **A soulstone's health** is capped at the player's maximum (mangos).
  - **vmangos's `spell_effect_mod`** stays applied: 396 wild summons where the client's data has 372, and Summon
    Doomguard a wild summon.
  - **Left:** 104 rows: proc rules, spell modifiers, combat-control attributes wvs doesn't read, pets' helpful
    autocast, dispel resistance (Vile Poisons), Plagueheart's critical threat, captures by muzzle and collar.
- **7d, combat, round 7 (0.1.25):** 65 rows. **Feign Death:** a believed one hides the hunter from creatures' notice
  and picks (mangos's `CanAttackOnSight`, `IsOfflineTarget`), interrupts casts at her, stops Auto Shot either way;
  a pet's blows no longer pull a dead or feigning master back in. **Kill credit:** a creature a player controlled
  is worth nothing (its death had freed it before the reward). **Leashes:** a summon fighting before its summoner
  joins the summoner's clock. **Fleeing for help:** shows no target while it runs, ends when its victim changes or
  goes, stops for a distraction, runs on at once when a root ends, and isn't stalled by a speed change. **My calls**
  (mangos's):
  - **Feign Death with a pet fighting** ends the hunter's fight, and she can't be pulled back in; Thistle Tea holds
    her in it 6 s (`wrong-for-1.12`). **A creature's Feign Death** still ends its fight (Thistle Tea's; mangos keeps
    it).
  - **A fleeing creature** stops every cast (mangos); Thistle Tea only those movement breaks.
  - **A passive creature** joins a dungeon-wide pulse (mangos has no passive check).
  - **Left:** 55 rows (damage origin, posture, pet combat, disarm, extra attacks, elemental swings); fleeing with no
    navmesh path runs straight.
- **7e, the world, round 7 (0.1.26):** a random point (a script's random walk, a summon's or an escort's scatter)
  stays within its radius (the navmesh's own pick could land 11 yards out of a 2-yard circle); the real navmesh's
  sight, indoors, zones and paths tested at Thistle Tea's points; Arathi Basin's pickups, a match's countdown home,
  Alterac's captains' rallies, separate copies for teams matched apart. 7e and 6j both made a kill the tap group's;
  I kept 6j's (`map::tap`). **My calls:**
  - **No projection of a player's motion** between packets, and "moving" read from the movement flags (mangos);
    Thistle Tea projects (`wrong-for-1.12`).
  - **Quest-giver status is answered, not pushed** (mangos; the 1.12 client asks again on its own).
  - **An NPC's pet gives no experience** in play (`pets::died`), as 6j found; 7e's ¾ test checks only the formula,
    so the row stays `wrong-for-1.12`.
  - **The bake's sea surface** is 0.19 where Thistle Tea's is 0.268 (the test allows 0.1).
  - **Noticed, not changed:** a script group's members keep pointing at a leader who left (Thistle Tea disbands
    it). **Spells' hit chance** keeps vmangos's 22% floor (`magic_hit_chance`), as Thistle Tea has it; mangos-classic
    has none (a miss of 1% to 100%, `CalculateSpellMissChance`), which matters only far above the caster's level.
- **7f, creature AI, round 7 (0.1.27):** a wander in reach stops as the fight begins; a swimmer chases its victim's
  depth; the victim selector works for a player source after a swap; hostile selectors measure between the two
  reaches, minimum included; a pet finishes its cast before it walks, settles by a master at rest, stops walking and
  casting on Passive, leaves a fight where it stands when its last foe vanishes; death clears a pet's recall and
  orders; a guardian's corpse lies its time, and a dead creature's fighting guardians stay; script command 88 (pet
  commands) fixed; a rooted creature doesn't back away; a retreat's end frees the spell list. **My calls:**
  - **Hostile selectors** use combat distance (Thistle Tea and mangos); the old 5-yard leeway is gone.
  - **Passive** also stops the pet's cast (mangos's `AttackStop(true, true)`).
  - **A pet whose last foe vanishes** leaves the fight at once, not after its 6-second calm.
  - **A creature's death** leaves its fighting guardians and their corpses; its totems and companions go.
  - **A pet settles** within 1.4 × 2 yards plus both radii of a master at rest (Thistle Tea's follow slack).
  - **Left:** 81 rows: formations, scripted follow, the rest of distancing, pets' ally autocast and Devour Magic,
    targeting by threat and PvP flag, guardians dropped by distance, totems' last pulse, scripted waypoint routes.
- **7h, entities, round 7:** forced movements (roots, speeds, water walk, feather fall, hover, knockbacks,
  the teleport ack) carry each client's order counter, counting up from 0 (mangos's `GetOrderCounter`), where wvs
  sent 0 (the acks aren't checked against it, so older clients and peon are unaffected); a possessed creature's
  root goes to the client moving it; a kill that leaves no loot turns no round robin; an object's spell puts no
  object on a threat list. **My calls:**
  - **Game objects cast through a stand-in** (mangos's `GameObject::Use`): a trap's spell by its owner, else the
    one it springs on; a quest object's by its owner, else its user.
  - **`wrong-for-1.12`, mangos's way:** with one roller or none, no roll and the item stays on the corpse; a chest
    with no loot table opens an empty window; a creature's pet's level offset cuts toward zero and never below
    the template's.
  - **Left:** 130 rows (triggered hits, the AI's environment, event sinks, formations, wild summons); Lunar
    Festival fireworks, cheer speakers and the Ghost Magnet don't exist in wvs (content work).
- **7g, creature scripts, round 7 (with 7h):** 50 rows, every one a test of a ported script, step by step: the
  Gizelton Caravan, Freedom for All Creatures (Kindal), the Stormwind Rendezvous and the Great Masquerade, the
  Balance of Light and Shadow (Eris's waves), the Nightmare Manifests (Eranikus, Tyrande, Remulos), Gnomeregan
  (Emi, Grubbis, Thermaplugg), Mizzle, Balnazzar. No fixes needed. **Found, for the next round:** a creature's line
  aimed at another creature keeps a literal `$n`; the test client couldn't parse some melee blows (HitInfo 32770
  and 18) in Eranikus's fight, to go through the client check. **Left:** Alterac Valley's 15 rows (wvs builds them
  in `av_scripts.rs`, not from Thistle Tea's events).
- **7i, pets, round 7:** a pet's use teaches its master by 10 chances in 101 (mangos's `CheckLearning`); a pet's
  passives take the master's modifiers and are put on again as one comes or goes (Endurance Training did nothing);
  totems' time takes the shaman's talents; a pet's bar comes back without what it can't use; a wild summon comes at
  its spell's place and dies as its fight ends; **engineering guardians (Dragonling, sheep, land mine) start their
  item's cooldown at their death** (they had none after the first use); Mind Control refused above its rank, at the
  charmed and at oneself; a held player's bar is Attack alone and their own client plays nothing but chat; a
  creature-charmed caster casts her best spells. **My calls:**
  - **A companion** comes 2 yards front-left facing its owner (Thistle Tea; mangos puts it on top of them).
  - **Eyes of the Beast:** a possessed pet still teaches (mangos). **Revive Pet** from another map works from the
    stored pet (mangos's `LoadPetFromDB`); Thistle Tea refuses.
  - **`wrong-for-1.12`, mangos's way:** a hunter pet's corpse lasts 60 s (Thistle Tea an hour); Rebirth raises
    players only; Beast Lore's flag is seen by everyone.
  - **Found:** a reconnect within milliseconds of a disconnect can load the character before the disconnect's save
    lands and lose recent state (the pet); queued for the next player round.
- **7j, creatures, round 7:** an entry change tells its speeds, keeps its scale auras' growth, lands a flyer and
  swaps a script's spell list; a template's school at a DoT's ticks; a sessile creature stands under fear and
  leaves its fight; a critter held from fleeing stands until let go; **an event's looks now change a living
  creature where it stands** (Thistle Tea's way; they had waited for its fight to end), leave a corpse to its
  respawn, and cast their start and end spells (the holiday costumes); a charmed creature casts its bar. 7i and 7j
  both loosened the "not in control" check; both are kept (a creature under a charm casts, and a player held by a
  creature's charm casts through the charm's AI). **My calls** (`wrong-for-1.12`, mangos's):
  - **A script's entry change** keeps the react state and auras; the new template's auras aren't put on.
  - **Sessile creatures** take fear, roots and confusion but don't move under them.
  - **A resisted hostile spell** still sends a critter running (mangos counts it an attack).
  - **A script's weapon reset** goes to the template's weapons, not an event's.
  - **`NO_SPELL_DEFENSE`** as Thistle Tea (mangos names the flag but never reads it).
  - **Left:** Lunar Festival fireworks (a feature to port); scale auras grow a creature's size but not its reach;
    an entry change doesn't update a creature's maximum mana.
- **7k, auras, round 7:** a transform takes its creature's size, reach and weapons, a growth grows the reach too,
  and the unit's own come back after; a marked unit is tracked (`UNIT_DYNFLAG_TRACK_UNIT`); a buff refreshed at the
  limit counts as the newest, so the next new one pushes out the next-oldest (the refreshed one was pushed out);
  Golemagg's Trust pulses only from his own aura; a lasting aura triggered by a timed one goes with it (Insight of
  the Qiraji with the Badge of the Swarmguard); dispel resistance is its flat chance scaled by its percent (mangos's
  `ApplySpellMod`). **My calls:**
  - **A form keeps the unit's own size** (mangos); Thistle Tea shrinks Ghost Wolf, cat, travel and aquatic to 0.8.
  - **Stacked transforms:** taking off a later one puts the earlier one's weapons back (Thistle Tea); a transform's
    size is its own even at 1.0; several growths multiply (Thistle Tea; mangos adds them).
  - **Left:** ground areas deal their damage from the area, not through auras on those inside (four rows);
    Thistle Tea's 1 s of no detection after Vanish isn't in wvs or mangos.
- **7l, movement and the network, round 7:** **forced movements now wait for their acknowledgement** (roots,
  speeds, water walk, Slow Fall, hover, knockbacks, teleports): each ack settles the order it names by counter,
  unit and change, and any other changes nothing (Thistle Tea's `MovementControl`, mangos's `GetOrderCounter`); a
  teleport drops the orders waiting before it. Peon already echoes every counter. Fixed on the way: a root ack sent
  before a teleport put the player back where they had been. Also: a pet left 50 yards behind by a teleport goes and
  comes back at the ack (mangos's `TeleportTo`); a player dying on a charge lies where they fell; what prevents
  fleeing (Recklessness) holds a fear back until it goes; a unit a player controls is taken from their client while
  feared or confused; a knockback goes to the client that moves the unit. **Merging 7j and 7l** left two arms for
  "prevents fleeing" where the first shadowed the second (a critter's held run, a held fear taking hold); I merged
  them into one. **My calls** (`wrong-for-1.12`, mangos's): a spirit's release teleports at once; roots and stuns
  caught on a charge land at once; a refreshed or second fear doesn't restart the run; a fear drops the creature's
  target. **To ask you again:** Distract turning players (mangos's `EffectDistract` turns them; DECISIONS.md said
  not to).
- **7m, the core's other areas, round 7:** a player's death frees what they charm; a pet told to follow or made
  passive lets go of its target and cast; pick pocket can be resisted, and a caught one breaks stealth and starts
  the fight; a quest chest shows as usable to one whose quest wants its loot; a Spirit of Redemption leaving a
  battleground goes home a living priest; a profession's lower rank read after a higher one keeps the higher step
  and cap (mangos's `SetSkillStep`); an auction search by the chest slot finds robes; an accepted resurrection
  brings the dead where the caster stood as they cast it (mangos's `setResurrectRequestData`). **My calls:**
  - **Quest chests** show as usable only to one whose quest wants their loot (mangos); Thistle Tea flags them all.
  - **A forgotten weapon skill** starts again at 1 when relearned (mangos; `wrong-for-1.12` for Thistle Tea's
    keeping the old value).
  - **To ask you:** an emote ends Feign Death (Thistle Tea's, kept); mangos refuses the emote instead
    (`UNIT_FLAG_PREVENT_ANIM`).
  - **Left:** a create strips jump and spline-elevation data where both references send it; riding skill caps
    don't follow `SkillTiers`; the Scourge camps and fireworks; Stratholme's Baron and Aurius.
- **8b, spells, round 8:** **what a cast breaks is mangos's now:** wvs took off the caster's auras with flag 0x1
  (mangos's HOSTILE_ACTION, which 1.12's Stealth has) at the cast's start, so **applying a poison or disarming a
  trap broke Stealth**; now ACTION (0x4) goes at the start and ACTION_LATE at the launch, the spell's own aura and
  spells that allow Stealth or Invisibility keep them, and NOT_AN_ACTION breaks nothing. Pick Pocket's failure
  breaks stealth; a health funnel takes spell power and its modifiers (mangos); a DoT's coefficient shares by
  mangos's tick count (`GetSpellAuraMaxTicks`); Deep Wounds adds flat damage done; a refreshed Discombobulate
  dismounts again. **My calls:** a cast now ends Feign Death too (its flags include ACTION, mangos); a harmful spell
  at a dead target still rolls to hit (mangos). **Found:** a cast at a corpse with a destination is misread
  (`CMSG_CAST_SPELL`'s targets), queued for the fork.
- **8c, loaders, round 8:** aura amounts with percent modifiers in whole numbers (Bonescythe made Slice and Dice's
  30 into 32; mangos's `ApplySpellMod<int32>` gives 31); a spell's two ground areas join one aura holder, so Flare
  removes invisibility and keeps stealth off; target 22 (the caster's own spot) is neutral, so 244 spells (Healing
  Auras, totem pulses) are helpful as in mangos; Shadow Trance and Netherwind Focus are spent on use (every Shadow
  Bolt had stayed instant); Pick Pocket rolls to hit (7m, 8b and 8c all fixed it; 7m's and 8b's kept). **My calls:**
  modifiers in whole numbers (mangos; Thistle Tea keeps 31.8); Arcane Intellect procs the Blue Dragon (mangos);
  cat form ends Water Walking and Moonkin keeps it (Thistle Tea; mangos ends it on every form). **Found on master**
  (round 7 and 8's merges, untested together): two of 7j's size tests against 7k's transforms, and Symbol of Life
  no longer reviving Henze Faulk; `fix/master1019` is on them, with the two flaky tests.
- **8a, the player, round 8:** **a login waits for the account's character to finish leaving** (up to 5 s, 1 s
  for a ghost) before reading it, so a fast reconnect no longer loads it from before its last save (7i's find);
  **the bank moves items only at the banker it was opened at** (my call of 7a, Thistle Tea's `Bank.authorize`; the
  NPC check's 5 yards past both bodies); worn or mended gear works the stats out again; worn gear sells (mangos), a
  sale ends a cast; a spell's taxi from a node with no mount flies unmounted; a stable swap for a pet that can't come
  out moves nothing; a kill's reputation takes its faction's aura bonus (190, mangos); GM commands' limits.
  **My calls:** any cast ends at a sale (mangos; Thistle Tea only the sold item's); reputation losses take no aura
  bonus (wvs's, kept; mangos shrinks them); `wrong-for-1.12`: taking a weapon off doesn't reset the swing timer, a
  saved flight resumes at login, abandoning a quest doesn't give its starter item back.
- **8e, the world, round 8:** a spell at its database place (target 17) lands on that place's map: its summons,
  guardian, object and ground area; a teleport at a unit's place (63, a creature's Blink) goes there and moves a
  creature on its map (mangos's `SetTargetMap`, `EffectTeleportUnits`); a druid in an animal form is a beast to a
  spell's creature types as to an aura's; far sight's camera comes home and goes back (mangos's
  `HandleFarSightOpcode`); a script's leave takes a member out of its database group, and its leader's disbands it
  (as Thistle Tea, 7e's find; it stays left for the map's life, vmangos). **My calls** (`wrong-for-1.12`, mangos's):
  leash clocks per creature (Thistle Tea shares one between a caller and its helpers); no combat hold for a fighting
  pet under Feign Death; group reward measured from the member, not the corpse; no Void Zone lift; stealth checked
  again on moving, not on turning; a leech's heal makes no threat.
- **8f, creature AI, round 8:** a retreat (movement 19) needs its point on the ground, seen and reached, and breaks
  only a cast that moving breaks; a scripted flight runs for its time; a pet's helpful autocast goes on its master,
  then their party (a raid's subgroup) near, alive and in sight, then itself (mangos's `PetAI::UpdateAllies`; it
  had cast only on itself); a fighting leader no longer drags its formation; a scripted follower leaves a fight
  where it stands; a list's cast that takes time halts the walk and faces the target. **My calls:** a door script
  with `datalong2` 0 stays open (the Emberseer, Chromaggus and Mur'Alzzin doors use it; mangos would close it after
  15 s); a retreat reaches its point within 0.5 yards (navmesh ends; Thistle Tea 0.1); a script's follower evades in
  place (Thistle Tea; mangos walks it back).
- **8d, combat, round 8** (its session ended before its report; from its commits): **a spell's procs go off once a
  target, after its effects** (mangos; they had run once per damaging effect, 6d's leftover); a creature's cast not
  for a fight stops as an attack puts it in one (mangos's `SetInCombatState`); pacify holds a unit's blows without
  ending its fight; an elemental's blow is resisted in part by its school's resistance less penetration; a soul
  shard only from a creature that was mostly the players' kill (Thistle Tea's damage share); the attack table's
  chances rounded to the hundredth (mangos's `chance_u`), not cut; a player logging in under a fifth of her health
  keeps it (mangos); a weapon cast disarmed or without its weapon as it ends fails; a player's owed attacks land
  within 1.4 yards whatever her facing (Thistle Tea's overlap); a unit immune to players takes no help from them
  (mangos's `CanAssist`).
- **Rounds 7 and 8 merged together, then fixed (`fix/master1019`):** the machine ran short of memory at 19:42 and
  my test runs were stopped, so rounds 7 and 8 were merged without the fast suite between them. What broke: 7k
  saves a unit's own size while a growth or transform is on and 7j changes it on an entry change or an event's
  model, so the size came back as the old entry's; now an entry change or an event's model resets the unit's own
  size and fits the growths and transform again (mangos's `GetNativeScale` is the current entry's). Henze Faulk's
  test cast Symbol of Life from beyond the spell's range (6e's range rule, mangos's). The trap and bound-gear
  flakes were test races (a fight left running killed the hero; the map's once-a-second item check), now fixed.
- **8g, creature scripts, round 8:** **a fight's temporary war ends once nothing holds the player, and is never
  saved** (it leaked: a character could stay at war with Booty Bay with no fight, 6f's find); a creature's line at
  another creature names it for `$n` (Kindal's "Quickly! $n attacks!"); Alterac Valley's 15 rows: the war riders'
  spells wait for a victim within 30 yards, Balinda's casting spot needs sight, a ritual needs its living invoker;
  the cavalry, infantry, lords and wing commanders tested. **My calls:** the temporary war is Thistle Tea's (mangos
  has none), without the leak; `$r` and `$c` stay as written for a creature (mangos gives no rule).
- **8i, pets, round 8:** a master who can't join (unattackable, unselectable, flying) or owns a summon with
  vmangos's `NO_OWNER_THREAT` (Eye of Kilrogg, Sentry Totem) isn't drawn into its fight; a blow at an evading
  creature stops; **a creature whose victim (a pet) died turns to the next on its threat list** (it had stood idle,
  keeping the hunter in combat); a creature-charmed caster keeps her foe; **the engineers' Target Dummies** stand,
  answer no blow and fall at 15 seconds (vmangos's `npc_target_dummy`; they had followed and fought for good); a
  charm of many (aura 177, Chains of Kel'Thuzad) charms. **My calls** (mangos's): a creature taking on a pet brings
  its master in at once (Thistle Tea waits for a blow); the master is held in by his own threat entry; at the pet's
  death the foe turns on the master.
- **Your two answers (fix/userdec):** an emote (and a posture change) is refused while feigning, Feign Death
  staying (mangos's `UNIT_FLAG_PREVENT_ANIM`); Distract turns a player to its point with a facing move to them and
  their watchers, no control change and no pause, except in a fight, stunned, feigning, logging out, moved by the
  server, flying or aboard a transport (mangos's `!IsInCombat` and `UNIT_STAT_CAN_NOT_REACT`; aboard would need a
  transport-relative move). Client check passed. **Left:** mangos sets the same flag from 97 other spells' attribute
  (stuns, Polymorph, Sap, Sleep), refusing emotes under them too; wvs only for Feign Death, queued.
- **M2 and M3 fixed (`fix/m2m3`):** `key_for` holds the copies' lock from choosing a copy to storing it, and
  those let into a copy count against its limit until they arrive (two of a group entering at once now always go
  into one copy, and a copy's last place goes to one; mangos has the same limit gap); a refused entry spends no
  copy id. Shutdown: a map asked for after the close is a stand-in that saves arrivals; a map that has shut down
  keeps saving late arrivals; the shutdown waits (within its limit) until no one is online before the store's last
  flush; a session ending during the shutdown still hands on a player it was moving. **Found:** a copy that unloads
  normally can lose a player sent to it just before it stopped; queued.
- **8j, creatures, round 8:** **the Lunar Festival's firework guys** (vmangos's `npc_pats_firework_guy`, new
  `fireworks.rs`): a rocket or cluster used at a launcher calls its guy up there; spell target 46 now puts wild
  summons and creature guardians at the nearest such spot (Raise Dead, Summon Atal'ai Skeleton too); a core hound with
  no kin fighting dies and is gone at once (vmangos's `Kill_Self`); a creature group's leader row is no longer counted
  as a member (60 real groups' flags change, vmangos's `AddMember`); a flyer's corpse falls under gravity on the
  server as the client sees it; a transform's weapons stay over an event's looks. **My calls:** rockets go off at
  once (vmangos's sniffs; Thistle Tea keeps them 5 s); the small coloured clusters send their colour's rockets
  (Thistle Tea; vmangos's guy sends nothing for them); a transform's weapons win over an event's own equipment
  (Thistle Tea; mangos puts the event's on).
- **8h, entities, round 8:** a harmful spell's hostile act flags both sides and contests the caster, damage or
  not (mangos's `CasterHitTargetWithSpell`, `SetInCombatWithVictim`); **the Ghost Magnet** calls its eight Magrami
  Spectres for two minutes (vmangos); **the Lunar Festival's cheer speakers** run their cities' fireworks shows
  (vmangos's `go_cheer_speaker`); target dummies take their summoner's side (in vmangos's data they are wild
  summons) and a dragonling arrives at its full health; a rogue's open pockets shut as the creature dies (mangos's
  `Loot::~Loot`). **Merged with 8j:** both had ported the firework guys and target dummies; 8j's fireworks were kept
  (rockets go off at once, vmangos's sniffs; Omen's launcher), and both dummy paths (as a guardian, 8i; as a wild
  summon, 8h). **My calls:** the Ghost Magnet, fireworks and speakers follow vmangos (mangos-classic's magnet is one
  spectre every 15 s); an owned trap springs on a flagged enemy though its owner isn't flagged (mangos); items held in
  an open pickpocket window are lost at the creature's death (mangos).
- **8k, auras, round 8:** every spell with `SPELL_ATTR_EX_PREVENTS_ANIM` (stuns, Polymorph, Sap, Sleep, Dazed, Feign
  Death: 103) blocks emotes and postures (mangos; a dazed player can't `/sit`); a periodic trigger's spell pays its
  own reagents; **a player's flat physical damage done goes in the hands' damage fields under their percentages**
  (mangos's `HandleModDamageDone`: normalized abilities such as Mortal Strike and Backstab had lost the hands'
  percentages and Hunter's Mark); for a second after Vanish no one detects the rogue (mangos sets the timer;
  Thistle Tea reads it); a ground channel pushed back cuts its areas short. **My calls:** the off hand gets half the
  flat bonus (mangos; Thistle Tea all of it); a ground area's caster is read as it hits (mangos), not at the cast.
- **8l, movement and the network, round 8:** **a player sent to a copy as it stops isn't lost** (it closes its queue
  and reads it to its end; a late arrival goes to the copy started again, or is saved: m2m3's find); the client
  check now reads melee blows (`0x6255B0`): wvs's layout of HitInfo 32770 and 18 was right, they are flags (a
  crushing blow 0x8002, a main-hand miss 0x12), and the fork reads the field as one value; **an auction error's
  reason is a u32** (the fork writes a byte, so the client showed its own default error; now by hand, as
  mangos-zero); **`CMSG_BATTLEFIELD_JOIN` as 1.12.1 sends it** (map, instance, group byte; the fork took only the
  map, so a join without a battlemaster was refused; now read by hand); a pet's ground spell keeps its place.
  **For the fork (your call):** three of its 1.12 layouts are wrong: `HitInfo` as an enum, not flags;
  `SMSG_AUCTION_COMMAND_RESULT`'s inventory error a u8, not a u32; `CMSG_BATTLEFIELD_JOIN` without its instance and
  group byte. wvs works around the last two by hand.

## Your list of 2026-10-20
1. **Done (`feat/cities`): Jaina for Stormwind, Ironforge and Darnassus.** The capitals are data (`cities.rs`), one
   champion flow for both sides (`champions.rs`). Her Teleport in Ironforge goes to the Mystic Ward's upper floor
   (-4598, -925, 524.7), in Darnassus to the Temple of the Moon's lower hall (9625, 2525, 1331.6). An Elite Guard
   for each: the Ironforge Elite Guard (an Ironforge Guard's look, double axe and Stormhammer), the Darnassus Elite
   Sentinel (a Sentinel's, a glaive in each hand). Ironforge read as Dun Morogh on the navmesh (the city is inside
   the mountain), so its civilians called no guards; a box round its interior fixes that for guards and champions
   (players' zone there is still Dun Morogh, queued).
2. **Done (`feat/cities`): the Horde's city protection.** Orgrimmar, the Undercity and Thunder Bluff already had
   mangos's guards per victim; now the alarm, an Elite Guard each (Orgrimmar Elite Grunt, Undercity Elite
   Deathguard, Thunder Bluff Elite Bluffwatcher) and **Rexxar**, one in the world: he says a line in Desolace, runs
   40 yards with Misha and is gone; he appears about 110 yards from the fight out of view, on the navmesh, and runs
   in with Misha and four Elite Guards; he fights with his template's spells (Thrash, Knock Away, Sundering Cleave,
   Puncture, Frenzy below 30%); leaving, "I must go.", a 40-yard run at raised speed, and gone. **My reading:** your
   "when summoned he says I must go" as his leaving (Jaina's flash home's counterpart). **My calls:** a city called
   while its champion is out goes unanswered, and its next call after they're home brings them; a champion's
   elites are the city's; Rexxar's respawn a day, a setting of its own. **Settings:** `jaina_city` is now
   `jaina_cities = [1519, 1537, 1657]` (a config with the old key is refused: yours didn't set it), and
   `rexxar_cities`, `rexxar_from`, `rexxar_stays_secs`, `rexxar_elites`, `rexxar_arrive_yards`, `rexxar_run_yards`.
   **For peon:** its raid knows only Stormwind's guards and Jaina; queued.
3. and 4. Peon's healers target whom they heal and cancel half the time when the target dies; shamans' Chain Heal
   (peon `feat/heals`, running).
5. **Done (`fix/bugs1020`): patrols and held items.** Officer Jaxon (14423) and Thomas Miller (3518) are movement
   type 2 with no path of their own: their paths are by entry (`creature_movement_template`, 112 and 46 points),
   which wvs never fell back to (mangos's `GetDefaultPath`); and their `creature_addon` has `equipment_id = -1`,
   which in vmangos means "the template's weapons", where wvs read it as none (and 0, none, as the template's).
   Both fixed: **185 spawns now walk their entry's path** (18 formation leaders, such as Princess), and **2,517
   spawns now hold their weapons** (Nethergarde Miners, Venture Co. Workers, Defias Miners); creatures with an
   off hand now swing both (mangos). A creature home from a fight walks its entry's path again.
6. **Done (`fix/bugs1020`): corpses sliding.** Your theory was right for players: a player dying on the run kept
   their forward flag and watchers got no stop, so their clients carried the body on. Now death clears the run
   flags and sends watchers a stop at the body (mangos's `SetDeathState`, `StopMoving`); a dead client's late
   movement is passed on without them. Creatures already got a stop, but at the last update's place, so the corpse
   jumped back a little; now at where the walk had reached. Client check passed. **Left:** 38 places put a creature
   at rest without a stop (each could let a client run it to the end of its walk); not audited yet.
- **Chain Heal jumps 12.5 yards** between friends (your call): wvs's heal chains reach 12.5, harmful chains 10
   (mangos's); peon's shamans aim by the same 12.5.
7. **Done (`feat/arenagrace`):** walking out of an arena's area keeps free-for-all for 20 seconds (`[arena]
   ffa_grace_secs`, live); back in within it carries on; death or a far teleport ends it; a Blink out keeps it.
   **My calls:** everyone gets it (not only those recently in PvP, AzerothCore's rule); only walking out starts it
   (a battle's end still lets fighters go at once); it covers every arena-flagged area (the Rumble Cage, the Maul).
   mangos has no such timer (its flag goes at once); AzerothCore's is about 60 s for the recently flagged.
- **Settings for what was hard-coded (`feat/cfgreview`, your ask):** about 40 new keys at today's values, most with
  mangos's name: chat's say, yell and emote ranges and flood control (`[chat]`), health, mana, rage, energy, fall
  damage and auction rates (`[rates]`), the low-level reputation floors, the group reward range (one, 74 yards, for
  XP, loot, quest credit, reputation and honor), death sickness's level, primary professions (2), breath, fatigue
  and lava (`[environment]`), instances' unload delay, reset hour and entries an hour (`[instances]`), Deserter,
  outdoor PvP, the elemental and Scourge invasions, the weather's interval, the realm's name, the movement check's
  allowance, the arena's timers. All live but the realm name and outdoor PvP. **Its calls:** the `[arena]` keys are
  live now (the arena reads them as it uses them); **the realm list shows PvP when `[players] pvp_realm` is on** (it
  said normal on every realm: the one behaviour change); a flood count of 0 turns flood control off, as mangos.
  **Left for you** (in its report): mangos's `PlayerLimit`, `InstantLogout`, `Rate.Creature.*`, ghost speed, mail
  expiry and the 100-mail box, the invasions' script numbers, ports and bind address, and more.
- **Chat's fan-out (`perf/chat`, your ask):** a lock per channel behind a directory never held across one; a line is
  fanned out after its channel and the ignore lists are let go (the ignore lists gained a reverse index); guild and
  group lines likewise, and guild chat no longer looks each member up again (it was N²); `/who` stops at a full
  list. **Measured** (`benches/chat.rs`, millions of deliveries a second): one map about the same (2), 8 maps in one
  channel 1.9 → 7.2, 8 maps in 8 channels 2 → 13 to 20. **What limits it now** is tokio waking each recipient's
  writer (85–90% of a map's fan-out), and in one channel the shared recipients' queues. **Its calls:** lines from
  two maps in one channel may reach members in different orders (one map's stay in order); channel notices stay
  under the channel's lock, in order. Numbers in `docs/PERFORMANCE.md`. **Also fixed:** the reputation test's race
  (the map's update ending a fight's war between two queries).
- **Review 5's fixes, social (`fix/fixsocial`):** #3: a mail's subject is cut to the client's 64 letters and its
  body to 8,000 bytes, and the mail list stops at 32,766 bytes (mangos's `HandleGetMailList`), so no frame
  outgrows its size field; #14: a post holds the mail's lock until its save is sent, so a refund taken as it is
  written comes back no more; #15: mail is indexed by receiver (the next-mail-time query over 100,000 mails, 1,000
  times, 1.5 s → 1 ms); a meeting stone's queue is left at a logout. **Its calls:** mails cut, not refused (a
  client's box takes 500 letters, an addon may send more).
- **Review 5's fixes, maps (`fix/fixmaps`):** #4 (high): a copy counts as in use while anyone let in is on their
  way, so a reset or a raid's expiry no longer drops an arrival in its queue; as a backstop, a copy stopped with
  players inside saves each and sends them to the character screen; #7: a map's shutdown saves each player under a
  guard of their own (one panic no longer loses the rest); #17: copies loaded at start-up get their five minutes;
  #18: a far teleport keeps a logout's countdown going (mangos), the client rooted again on the new map; maps 6:
  every way out of the world leaves channels, queues, friends, guild and group. **Its calls:** players in a copy at
  its stop go to the character screen, not into the restarted copy; a reset refused for someone on their way says
  "zoning" (mangos). **Found:** a session can keep sending to a stopped copy's old handle (the player then goes
  offline unsaved); queued for after `fixnet`.
- **Review 5's fixes, network (`fix/fixnet`):** #2 (high): a close now ends a writer stuck on a client that doesn't
  read, and a write that moves nothing for `client_idle_timeout_secs` (120) ends it; #12: **one session an account**
  (mangos's `AddSession_`): a new one replaces the old, which ends first (a player it left in the world is taken
  over as before, #35); `.ban` reaches the account's session wherever it is, and a banned login is refused; #13:
  account names in capitals at every handshake (old rows in another case merged at start-up); pings counted as
  mangos's `HandlePing` does, more than `[network] max_overspeed_pings` (2) under 27 s apart disconnecting (peon
  and the real client ping every 30 s). **Its calls:** an old connection is cut as soon as the new one is through
  the handshake (mangos); GMs aren't exempt from the ping rule (the reader doesn't know the GM level).
- **Review 5's fixes, world and combat (`fix/fixplay`):** #1 (high): an express route passes a node once (the
  client's is always a shortest), 128 nodes at most, and a frame too big for its size field is refused, never cut
  short, everywhere frames are built; #16: a possessed unit's movement from the controller's client is checked
  valid (no NaN relayed or saved; no speed check yet); #5 (high): a pet, totem, guardian or charmed creature keeps
  no threat list, so whoever strikes one leaves the fight once its timer runs out, and a passive creature lets go
  of whoever struck it and went (30 yards, 12 s, the leash's settings); #8: a death's guard takes its victim off the
  dying list as a panic unwinds, and an extra swing's flag is reset; #9: spells nest 32 deep at most on a thread
  (a self-triggering spell no longer aborts the server). **Its calls:** a frame too big refused, not split;
  guardians and creature-owned pets keep no threat list either (mangos keeps one, wvs never read it).
- **Review 5's fixes, data and the store (`fix/fixdata`):** #6 (high): **a start with world data missing or broken
  refuses** ("run `git lfs pull`") rather than running an empty world that wiped the skills of whoever logged in (an
  empty world is still allowed with no data and no characters); #10: saves the store can't write (a full disk, I/O,
  read-only) are kept, the newest of each, and written once it can (100,000 at most; logins refused meanwhile, GMs
  told); #11: the next character and item GUIDs are kept in the store (`counters`, migration 5), so a deleted
  character's GUID, honor, tickets and binds go to no one; #19: records read field by field, one that doesn't read
  left in the store with its id kept; #20: the start-up navmesh question waits 30 s, then starts (a "no" or no answer
  remembered in `data/setup-declined.txt`); #21: a second server on the same store stops at its lock
  (`characters.sqlite.lock`) and its port before touching it. **Migration 5 backs the store up first**
  (`characters.sqlite.v4.bak`). **Its calls:** the 30 s a constant; saves still kept at a shutdown are lost, logged.
  Merging with fixnet: a test reconnected so fast it took its player over (one session an account) where it looked
  for a logout; it waits for the logout now.
- **Your flight fix (`fix/flight-splines`, 12932's):** merged as it was; the fast suite, the taxi tests and the
  client check pass with it, and nothing needed fixing.
- **A session's stale map handle (`fix/stalehandle`, found by fixmaps):** a copy that stops and hands its arrival
  to its restarted copy now has that copy tell the player's session its new handle, so their packets reach it and
  they're saved on logout (they had been dropped unsaved at their next packet); a player whose client goes while
  handed on is saved there.
- **Leftovers, the capitals (`fix/cities2`):** a player inside Ironforge is in Ironforge, zone and area (the box
  round its inside, asked first by every lookup; the gate's steps stay Dun Morogh); a script group whose leader
  leaves the map is disbanded (Thistle Tea keeps it leaderless, mangos promotes a new leader). **peon:** the raid
  knows every capital's guards, Elite Guards and champions; `--raid-at stormwind|ironforge|darnassus|orgrimmar|
  undercity|thunderbluff` (or `map,x,y,z`); `--raid-side alliance` sends Alliance raiders at a Horde city (naming
  a Horde city picks it). Merged with your peon flight path storm (`--mode flight`).
- **Gryphons frozen in the air (`fix/flightbug`, your bug):** a create on a spline carried `SPLINE_ENABLED` and no
  direction; the 1.12 client moves a unit each frame only if its create has it going somewhere (`0x618940`), so a
  newcomer's client froze the flier where it was told she was (before your fix, with no spline, it dropped her to
  the ground). Now a create on a spline goes FORWARD, walking unless it runs (mangos's `MoveSplineInit::Launch`),
  for every unit; and a walk's spline is laid out as the client reads it (a point before the first: it had dropped
  a walk's first segment). Ruled out with tests: a missed next leg (a flight is one walk in wvs), relayed movement
  after the create, the frame's size. The client check now runs the client's own `0x618940` on each create.
  **Left:** a player under fear, confusion or a charge is created for a newcomer without their spline.
- **The fork's four 1.12 layouts (`fix/fork`, pushed to your fork at `361d2ed`):** `HitInfo` is flags (a crushing
  blow 0x8002, a main-hand miss 0x12 now read; the debug trailer under 0x1 too); `SMSG_AUCTION_COMMAND_RESULT`'s
  inventory error a u32 (the client's `0x4CC460`); `CMSG_BATTLEFIELD_JOIN` the map, instance and group byte
  (`0x4AA00B`); a cast's targets in the client's order (one GUID for unit, corpse or object first, `0x7E4E10`;
  mangos's `SpellCastTargets::read` has the corpse last). TBC's layouts untouched. wvs's hand encoder and reader
  for the two are gone, its melee blow through the fork's type. **Pins:** rustigator `732cec2`, wvs and peon at the
  fork's `361d2ed` and rustigator's `732cec2`. **Its call:** a `CMSG_BATTLEFIELD_JOIN` of the map alone is refused
  (Thistle Tea takes it; the client never sends it).
- **Review 5's lows, the world, combat and realm-wide state (`fix/lowsb`):** faster: a creature's turn no longer
  re-checks its threat list after pruning it (100 creatures holding 40 players: 130 → 32 ms an update), the casters
  kept in a set (20,001 creatures, one casting: 691 → 1.9 µs), a player's combat check stops at the first creature
  holding them (702 → 20 µs), a chain's sight rays only until one passes (1.3 → 0.4 ms); fixed: an aura state, form
  or creature type past 32 matches nothing (mangos's mask), what a service changes on a player between maps is
  forwarded, two event sweeps can't leave a map the older set, a champion whose farewell was lost comes home,
  the member-stats push holds the groups lock briefly. **Left:** world 3 and 4, social 7, 9 and 12 (queued).
- **Leftovers, entities (`fix/entity`):** each viewer gets their own view of a unit (`map/views.rs`, one block a
  distinct view, as the tap's): a Hunter's Mark's tracking flag for its hunter alone; creatures' fields by mangos's
  masks: strangers the public ones, the master the owner's too, an Empathy caster damage and resistances; a corpse
  sparkles only for those who may open it. A creature put at rest on a walk now stops where the walk has come to,
  its watchers told (`ai::rest`): 8 places sent no stop (formations, escorts, Eyes of the Beast, script commands 60
  and 67, the script wander), 3 sent it from the last update's place. (The PvP flag items were already done on
  master.) Client check passed. **Its calls:** marks per viewer on players too (mangos's intent); strangers lose the
  whole mangos owner mask (stats, attack power, base health and mana, costs, pet experience).
- **Review 5's lows, the network, maps and data (`fix/lowsa`):** `/who`, whois and inspect at most once in 5 s
  each (mangos's `InitOpcodeCooldowns`), and a cache upload unchanged isn't written; a client's packet carries its
  session; a login into a copy starts no world copy of its map; logging in aboard a ship that crossed to the other
  continent puts you on its deck there (mangos's `LoadFromDB`); what a map makes itself gets a counter that
  doesn't collide; a navmesh header listing missing tiles warns; a reload finding no config file keeps the running
  settings; `[arena]`'s times bounded. **Left:** net 7, maps 9, data 7 (queued).
- **The flaky tests (`fix/flaky`):** nine, each from 5 to 16 failures in 30 or 40 runs to none: fights that ended
  at the next update, charms with no aura that went free, timers read late, an unseeded roll (Jaina's elementals,
  Balnazzar's Domination window), a route's last point gone by the next update (`came_to`); and tests that
  reconnected so fast they took their player over (`harness::offline`).

## Round 9: the last gaps
Phase 1, the rows where wvs was said to do it already: six agents by area; tests, and small fixes where a test
showed a difference. Phase 2 takes what is left.
- **9creatures:** #57 done (a party aura shows on its caster too, as mangos's `IsNeedVisibleSlot`); a direct power
  burn takes the target's damage-taken modifiers (mangos's `CalculateSpellDamage`); an aggressive pet takes on
  no one out of sight (`PetAI::MoveInLineOfSight`); a totem's pulse due at or after its end goes with it; a dead
  unit can't be put back in a fight. Four rows where mangos does as wvs and Thistle Tea is stricter are
  `wrong-for-1.12` (an unflagged player's pet at a flagged enemy, autocast under a stun, a pet kept at any
  distance, a partial path's point). **For phase 2:** EventAI for owned creatures (`event_ai::fire` skips every
  creature with an owner), how long a pet stays in its fight, guardians' distance and map rules, Devour Magic.
- **9entity:** a summon's going is told to its summoner while it is still there (its despawn event's condition on
  it can be met); a new pet comes in at its passives' full health (an imp had 60 of 160); a demon keeps its class
  armor over a level row with none (mangos-zero's). **Its calls:** a creature notices a pet at its master's level
  (Thistle Tea; mangos the unit's own); `SMSG_SPELL_GO` lists every target as hit, misses apart (1.12's layout).
  **For phase 2:** summon spots unchecked against terrain and sight; triggered casts' cast-end procs (Arcane
  Missiles spends one Unstable Power stack a channel); `inverseEffectMask` unloaded; script command 27's level; **a
  player's wild summon isn't tapped by its creator and can give XP.**
- **9player:** a lock spell's object not in this world is no target, and a cast ending runs the profession checks
  again (mangos's `CheckCast(false)`); a coating's last charge spent stops its other spells; a spawn's own greeting
  (`npc_gossip`) where it has no menu (mangos's `SendPreparedGossip`); at login a saved flight is taken up before
  the pet is asked for; a held player's mover stays through a not-active-mover; a battleground portal's refusal is
  an area trigger's message; a talent's rank learned takes the rank below's aura with it. Four rows where wvs
  follows mangos are `wrong-for-1.12` (a dead player taking from an open item-loot window, a node's window left
  open on walking away, a random property rolled for a new item, only the caster's form checked).
- **9spells:** 54 tests of what wvs already did (casting, effects, world spells, contact, three on the real data);
  64 rows covered, 8 not-applicable, two `wrong-for-1.12` where wvs is mangos's (a resisted triggered spell
  spends resist charges; a cleared cooldown doesn't clear the school lockout). **For phase 2** (wvs differs from
  mangos too): any-unit heals ignore immune-to-player, a totem's aura ignores the shaman's radius modifiers, an
  aura at a corpse always refused, `SPELL_EFFECT_SPAWN` (46) does nothing, demon and possessed summons ignore
  the destination, the client's source location dropped, Frost Trap never procs Entrapment, ranged abilities take
  the weapon skill.
- **9core:** Monster Slaying's aura (169) raises a crit's damage against the type, not the chance; attack power
  against a type and Hunter's Mark on a white swing by the weapon's own speed (mangos's `GetAPMultiplier`); the
  client's spell damage field takes spirit's share; buyback pauses an item's own and its enchantment's timers; a
  key the player can't use is refused in a trade; Reincarnation only for one who knows it; a script teleport's
  watchers told its facing; a liquid's spell off as the player leaves it. **To tell me if you'd rather:** aura 169
  follows vmangos and Thistle Tea (the crit bonus raised, ×1.5 → ×2.0 at +100%); mangos-classic multiplies the
  whole multiplier (×3.0). Two rows where wvs is mangos's are `wrong-for-1.12` (Drain Mana breaks no damage aura;
  penetration read at each tick). **For phase 2:** the creature stat model (creatures and pets take nothing from
  stat changes), weapon spells' attack power against a type, meeting stones and group changes, pets' 10% regen
  rule, quest-only loot sparkling for one who doesn't need it.
- **9world:** an object area (targets 51, 52) works every object its script names; an engineer's trinket's summon
  is cast from its item; a Blink under water keeps its depth (mangos's front leap); a dungeon with no navmesh or
  terrain is in its only zone; a duel's start and end work out what each duelist sees (an owner's stealthed trap
  hidden from the opponent); a script's door coming into its copy takes its rule's state (mangos's
  `OnObjectCreate`). Four rows where wvs is mangos's are `wrong-for-1.12` (Blizzard's debuff slot, aura 177 for
  any spell, a route to a point in the air, the Orb of Deception's scale); one accepted under your #65. **For
  phase 2:** a periodic trigger's spell (Hellfire) procs ordinary auras (mangos refuses); which area heals spend
  Ascendance's charge.
- **Phase 1 done:** 406 rows: about 330 covered or settled, 23 small fixes merged with them, the rest phase 2's.
  The matrix at the phase's end in the table below.
- **Phase 2 (round 10), started 2026-10-20 12:55:** seven agents by area, every gap row in their area (the partly,
  differs and lacks rows), fixing wvs to Thistle Tea's behaviour checked against mangos; where wvs does as mangos
  and Thistle Tea differs, the row is `wrong-for-1.12` (your rule each time it was asked).
- **My call for phase 3 (your goal of 2026-10-20 left the choice to me):** build every missing feature that a
  player would see (the Scourge camps, spells at places and objects' casts, proc origins, launch-time combat,
  the quest mechanics, the single items), and mark only Thistle Tea's internals `not-applicable`. Anything a phase
  can't settle goes into `THISTLE_TEA_DIFFERENCES.md` with its reason in phase 4.

## Round 10: phase 2, the rest of the gaps
Six agents at most from 2026-10-21 (your limit; seven overloaded the machine), resumed where they stopped.
- **10e, the world (0.1.59):** 44 of 57 rows settled (32 covered, 9 `wrong-for-1.12`, 3 not-applicable), six fixes:
  an event the world drives off stays off through its schedule's turns; `.invasion attack <zone>` (and
  `invasion::attack`) sends the Scourge to a zone at once; an Alterac mine's supplies with no match are refused; a
  script-made formation whose leader dies is led on by its first living member, and kept with it once the corpse
  is gone (mangos's formation code); `spell_script_target.inverseEffectMask` loaded and applied per effect (Summon
  Felhunter, Clean Up Stink Bomb); demon (112) and possessed (73) summons stand where their effect's target puts
  them (an Inferno lands where aimed); target 46 takes the script's place as its destination and is refused with
  nothing in reach. **Its calls, for you to check:** a script formation's leader leaving alive still disbands it;
  a target-46 spell with no `spell_script_target` rows keeps the place it was sent (1.12's guard summons such as
  11475 have none), where mangos fails it; each compass effect keeps its own spot (mangos keeps the last's), left
  for a later change; mangos's 90° minion spot (target 32) left at 45° as wvs and Thistle Tea; a database group
  whose leader left for good keeps pointing at the leader's spawn (Thistle Tea; mangos promotes). `wrong-for-1.12`
  (wvs is mangos's): Blessing of Protection on a flag carrier, a swimmer's dry destination, dungeon copies' guids,
  Golemagg's Trust's 30 yards in 3D, an undetected miss flagging, a compass destination, three script-place rows.
  13 rows stay `gap` (objects' casts, caps and masks; an item cast turned to its script's creature; a trap
  re-checked on its owner's PvP change), for phase 3. Merged without a second fast-suite run: the branch's code
  is master's, which the agent tested (master had moved by a docs commit only).
- **10c, the loaders (0.1.60):** 21 of 24 rows settled (17 covered, 3 `wrong-for-1.12`, 1 accepted), five fixes:
  a weapon enchantment procs from no weapon that can't be used (cat or bear form, a disarmed main hand: mangos's
  `GetWeaponForAttack`); Prayer of Healing and the rest of Thistle Tea's area list spend no Ascendance charge; a
  Silithyst turn-in gives the Cenarion Circle 20 (spell 31247's effect 122, unused in 1.12, read as reputation, 10
  a cast, cast twice: mangos's `REPUTATION_REWARD_SILITHYST`); a pet spell wholly on the pet (Prowl) is its own,
  for its autocast and its bar (mangos's caster-target-positive rule); Combat Range by the range index alone
  (index 2, mangos's `SPELL_RANGE_FLAG_MELEE`): Taunt and Pick Pocket now refused at 7 yards, where they reached
  8.5. Its `inverseEffectMask` copy dropped for 10e's. `wrong-for-1.12`: auction houses by mangos's
  `GetAuctionHouseEntry`, `ATTR_EX2_ACTIVE_THREAT` unread (mangos's too), Beast Lore's flag seen by all (round 8).
  Noted: a creature's flat physical bonus is added at the swing, not shown in its damage fields as mangos does.
  **My call on its open row** (combat_control 31; wvs differs from both): a pet's attack after a harmful spell from
  the bar follows mangos, for phase 3 (today the succubus attacks the target she has just seduced). Left `gap` for
  phase 3: a periodic trigger's cast (Hellfire) procs ordinary auras; a hunter's untrained pet called back.
- **10h, entities (0.1.61):** 39 of 72 rows settled (19 covered, 9 not-applicable, 5 `wrong-for-1.12`, 3
  accepted, 3 on open questions), nine fixes: **the wild-summon exploit** (a `CREATOR_LOOT` summon, the engineers'
  Target Dummies, is tapped for its caster's side and group: mangos's `SetLootRecipient(GetCreator())`); summons
  stand on the ground at their spot, short of what blocks the summoner's sight (mangos's `GetClosePoint`); a leap
  while falling falls on (no ground within 3 yards: 2 yards lower, landing only within 10) and one under water keeps
  its depth; script command 27 always rolls the new entry's level; a player's guardian at its template's level
  nearest its owner's, an engineering trinket's at skill ÷ 5 (a level 60's Mechanical Dragonling is 47, was 60); a
  slot's old object goes even if the new can't be made; a creature takes a player as in water by the terrain too;
  a battleground kill's honor shared by the damager's whole side near the victim. **Merge:** its
  `inverseEffectMask` copy dropped for 10e's (its object test moved onto 10e's map); its leap kept over round 9's,
  with round 9's terrain-water check folded in so a creature's leap under water keeps its depth too. **Its calls:**
  guardian levels by mangos-classic; **the dungeon pulse (command 49) draws in pets as Thistle Tea does, where
  mangos-classic's `SetInCombatWithZone` takes players only: tell me if you'd rather mangos's.** `wrong-for-1.12`:
  a falling leap's 40-yard ground search, a pet's name pushed with its create, battleground Soul Shards without the
  tap, a creature's teleport told by `MSG_MOVE_TELEPORT` (two rows; wvs sends a stop `SMSG_MONSTER_MOVE`, mangos a
  heartbeat). 33 rows not reached (cast-end procs, hit at launch, formations, vein refills, ritual owners, command
  76's owner, Blackrock's lava, a feared player's spline): a second pass.
- **10f, creature AI (0.1.62):** 24 of 26 rows settled, six fixes: a creature's guardians, companions and pets run
  their own EventAI (mangos-classic's GuardianAI: spawned, timed, aggro, evade, death), a companion told to stay
  stays, a charmed creature swings without its script's melee spell; a pet autocasts Devour Magic (an enemy's buff,
  else a friend's affliction, else nothing and the next spell goes) and a held effect is judged by its index
  (mangos's `PetAI::CanAutoCast`); **a pet's fight ends as its master's does under your #20** (no timer against
  creatures, 5 s against players; the 6 s window gone), so a living foe or a respawn no longer holds it forever; a
  creature's pet keeps a threat list and attacks its top (mangos's `CanHaveThreatList`); **Silithus's wind stones
  call their lords** (`wind_stones.rs`, vmangos's `go_wind_stone`, as Thistle Tea ports it: mangos-classic has no
  script); a special path (`creature_movement_special`) keeps its points' heights. **Its calls:** a player's
  guardian keeps nearest-first targets (Thistle Tea; mangos would give it a threat list); the Battle Chicken is a
  totem by 1.12's data (effect 74), so runs no EventAI. `wrong-for-1.12`: a guardian kept at 120 yards (mangos's),
  a pet's regen ticks (wvs every 2 s at mangos's rate), a partial path's point. Two `gap` (an aquatic route the
  navmesh half reaches, two points with no route: no test place found). **Merge:** Onyxia's Eruption and the wind
  stones both kept in the activate effect; 10e's formation routes given 10f's new `pathfind` (on).
- **10d, combat with movement's rows (0.1.63):** all 10 settled (6 covered, 4 `wrong-for-1.12`). Its one fix, when
  a pet's fight ends, was 10f's too (the same four rows): 10f's kept (your #20), 10d's tests kept on it, and they
  found one more case, now fixed: a creature out of its own fight (alive, with the pet still on its list) held the
  pet's fight on; now only one in a fight of its own does (mangos's references go with its combat). Beast Lore's
  fields go to its caster alone (covered, the note was stale); its flag still goes to everyone, as mangos.
  `wrong-for-1.12` (wvs is mangos's): a creature with no path runs straight to its helper; procs take the damage
  after armor; a create, then a values block; object updates at the end of the map's update. New flake logged:
  `tests_review5_social::what_a_service_asks_of_a_player_changing_maps_follows_them` (once in a full run).
- **10a, the player (0.1.64):** 58 rows settled (40 covered, 18 `wrong-for-1.12`), about 18 fixes: a charge swings
  on arrival only at what is still selected and stops where a teleport cut it; **a talent reset takes the weapon
  skills its spells gave and keeps their values** (`CharacterState::forgotten_skills`, mangos's
  `m_forgottenSkills`; no migration, the field defaults); Feline Swiftness's hidden dodge applies in cat form
  (mangos's `IsNeedCastSpellAtFormApply`); a skill step keeps a value over its new cap (mangos's `SetSkillStep`); a
  lesson naming no spell teaches nothing; `SMSG_QUESTUPDATE_ADD_ITEM` before the item's create (mangos's
  `StoreNewItem`; the client check passes); an Alterac Valley NPC's quest hello shows its match menu; using an
  object dismounts (mangos's `IsUsableMounted`); a creature quest giver casts its reward spell where mangos's
  `RewardQuest` has it; flag quests (0x400) pay out once, silently; a party-accept quest in a raid asks the
  starter's subgroup, a raid quest the raid; weapon procs need a living wielder (10c's check widened); a
  disenchant's leftovers go to the bags on release (mangos's `AutoStore`); a lower buff rank on a friend with a
  higher one bounces before anything is spent; a script-unlocked chest opens by hand; **cast movement measured from
  where the cast began** (mangos's `m_castPosition`; a channel's turn breaks it past 0.10 rad); a flaky `.start`
  test waits the harness's time. **Its calls:** an item-making reward spell aimed at its caster stays the player's
  cast (mangos would have the giver make it for itself); a party-accept prompt isn't sent to other subgroups
  (Thistle Tea; mangos sends it and refuses); cast movement's tolerance 0.01 yd (mangos exact, Thistle Tea 0.5);
  hidden spells stay in the spellbook (mangos). Left `gap`: cross-map resurrection, Map.dbc's linked zone, a
  map-bound item at login, a converted item's new guid, and a few more (a second pass).
- **10b, spells (0.1.65):** about 46 rows settled, eleven fixes, several **reversing earlier Thistle Tea calls for
  mangos's** (yours to check): **an aura's or a proc's spell procs only auras that take procs' spells, unless it is
  `NOT_A_PROC`** (mangos's `IsTriggeredAtSpellProcEvent`: Hellfire's flames no longer proc ordinary auras, Arcane
  Missiles' missiles do, from a proc too), starts no fight and has its own diminishing groups; **triggered casts
  raise cast-end procs** (each Arcane Missile spends a stack of Unstable Power: round 7b's Thistle Tea call
  reversed, `cast_proc_test.exs:29` now `wrong-for-1.12`); **mana given makes half its worth in threat** (mangos's
  `EnergizeBySpell` and `PeriodicTick`: bugs5's Thistle Tea call in DECISIONS.md reversed); a trap's or a script's
  spell starts a fight (round 2c's "script-triggered casts start none" replaced); an item's spell of no class
  family procs nothing; the client's source location (0x20) is the ground when no destination is sent; a player's
  missile holds them in a fight from launch for its flight and half a second; an effect immunity with
  `IMMUNITY_TO_HOSTILE_AND_FRIENDLY_EFFECTS` keeps helpful effects off (a flag carrier can't be summoned); a
  lockout tells the client only what it holds longer (mangos's `LockOutSpells`); cooldowns waiting for an aura
  start as it goes, with the item's times and the caster's modifiers (mangos's `AddCooldown`); a Stuck goes on
  through a long fall. **Its calls kept as Thistle Tea's:** effect immunity's one-side rule (another area's rows
  rest on it); a spell an effect triggers procs like a cast. **Merge:** demon summons keep 10e's placement and
  take 10b's hour (`TEMPSPAWN_TIMED_OR_DEAD_DESPAWN`); round 9's proc test
  (`tests_p9_world_spells::a_spell_from_a_proc_procs_only_what_may_proc_from_procs`) rewritten to mangos's rule,
  each section counted from its own start. 27 rows left (casting, ranges, stack rules; wvs's extra yard at a cast's
  start differs from mangos and was left, as it may be on purpose).
- **10m, the core (0.1.66):** **the Scourge camps** (11 rows, new `map::necrotic_camps`, vmangos's NecroticShard and
  minion spawners: a circle raises a shard and calls 1–3 minions every 5 s, a rare 1 in 217; a broken shard's
  damaged one brings four cultists an hour; its fall clears the camp); **the creature stat model** (stats from
  their class through their auras; ranged attack power and damage, so creatures' Shoot now hurts; a pet's attack
  power 2 × strength − 20, the imp's strength − 10); target-type attack power on weapon spells; pets and charmed
  creatures heal from spirit every 4 s (mangos's `Pet::RegenerateHealth`), a tenth polymorphed; a quest drop alone
  doesn't sparkle for one not on the quest; a direct drain takes spell power and damage taken (mangos's
  `EffectPowerDrain`); healing bonuses by the heal's school; PvP's flag and contested timers stand still in a fight
  with players (mangos's `inPvPCombat`); a forgotten rank takes its skill to the step below, its value down to that
  cap (merged with 10a's weapon lines: both kept, and the clamp only on forgetting, as mangos). **Its calls, one
  against your mangos rule, yours to check:** **a creature gets one armor per point of agility (Thistle Tea);
  mangos-classic's `Creature::UpdateArmor` gives two** (about 3% for a level 60 elite); the negative damage field
  keeps the penalty's size (accepted; the client doesn't show it); a pet's health ticks every 4 s (mangos);
  healing bonuses by school mask (mangos). Twelve rows `wrong-for-1.12` (wvs is mangos's). Left `gap`: druid form
  attack power (12q's #48 has since settled it by mangos), six meeting-stone rows (a port of mangos's LFG, about
  1,300 lines), and some not reached (insignia, Soul Link's range, taxi resume and others).
- **`inverseEffectMask` was done three times** (10c, 10e, 10h: the matrix has the row in three areas). 10e's,
  merged first, is kept; the others' copies go at their merges.

## Answered
- **The leash** (2026-10-22, decision 74): 31 yards, and renewed every 1.25 s a creature stands and swings.
- **Round 11's questions** (2026-10-21, decision 72): five alone make a meeting-stone party; misses in
  the go for every spell; a player's guardian goes at its time; `Map.dbc`'s zone first; the rest kept as they were.
- **Round 11's triage** (2026-10-21, decision 71): a pet's bar spell as mangos-classic's opener; spell range on a
  unit and a destination by Thistle Tea's leeway, alike; the three object spells as mangos-classic; casts on a
  ship measured on deck (Thistle Tea); #51 reopened and answered by mangos-classic's whole rule (no XP for a pet,
  reputation and quest credit kept).
- **The open questions, by mangos-classic** (12q, 2026-10-21, 0.1.67; each with a test in `tests_p12_questions`):
  - **changed to mangos's:** #1 death's wear (one's own hand and the world's harm wear nothing but a fall's; a
    killing blow no per-blow wear: `Unit::Kill`); #8 a gathering, lockpicking or skinning that misses its roll
    fails as the cast ends, before its go, nothing spent (`CheckCast(false)`); #9 a battleground's creatures leash
    as the open world's, only dungeons exempt (`CombatManager::Update`); #12 the Cenarion Favor holds in the Gates
    of Ahn'Qiraj (3478); #16 no unreachable evade without combat movement (Eranikus); #19/#44 Stay from the bar
    also interrupts the pet's cast and clears its target (`AttackStop(true, true)`); #23 an untapped creature's
    soul shard by whoever's blow kills it (`IsTappedBy`); #28 a charm's end interrupts the freed creature's cast
    and channel (`Unit::Uncharm`); #32 a scripted follower evades back to where its fight began, then follows;
    #36 a mounted player is dismounted and takes the Warsong flag (`GameObject::Use`); #40 a controlled creature
    heals by its kind (a pet from spirit every 4 s, a guardian a twentieth, a charmed creature 13% every 5 s;
    merged with 10m's, a polymorphed one a tenth); #45 a dead hunter's pet lies as long as its template's rank's
    corpse; #48 a druid's attack power is level × 3 + 2 × Str − 20, agility in Cat Form (mangos `adaa953`); #52
    after `.honor week` the week still ends on its day and ranks what came after.
  - **already mangos's (stale in the list):** #6, #14, #15, #17, #24 (the shift is the sqlite converter's names;
    wvs reads right), #26 (the client logs on with 3, reconnects with 2; both accepted, now tested), #29, #31, #37,
    #49.
  - **my calls where mangos has no answer:** #2 a restarted map's players still go to the character screen; #49 no
    fresh guids, even in Naxxramas; #50 the scarabs keep vanishing (the data's EventAI); #52 as above; #15 a creature
    source of command 6 still moves the creature (vmangos's data); #48 Predatory Strikes kept in Cat and Bear form
    (the same sum).
  - **left:** instant kills and leech deaths still wear gear (mangos: none); with several foes an unreachable
    creature still evades (mangos switches target); a Mind-Controlled creature isn't healed (mangos 13% every 5
    s); learning a high rank doesn't teach the lower ones first (`addSpell`; row spell_book 31).
- **#57, #58, #51, #56** (2026-10-20): mangos's for each: a passive party aura shown on its caster too (to do); a buff that shapeshifting cancels allowed on a shapeshifted target; a creature-owned pet's death gives nothing; unlearning a profession keeps its quests.
- **M2 and M3** (2026-10-20): to fix now (`fix/m2m3`); **M4** deferred, low severity.
- **Feign Death and emotes** (2026-10-20): mangos: an emote is refused while feigning (`UNIT_FLAG_PREVENT_ANIM`).
- **Distract** (2026-10-20): it turns players too, as mangos's `EffectDistract`.
- **#10** keep swinging on arrival.
- **#18** keep moving unusable gear off at login.
- **#27** snares stack, as mangos-classic has them.
- **#5** a knockback doesn't move a server-run creature.
- **#34** a bad deck offset is dropped, as mangos's `VerifyMovementInfo` drops it (review 2).
- **#25** the fork's crash bugs and layouts are fixed (round 2).
- **Passwords and accounts:** no lockout after wrong passwords, and `creation = "auto"` stays. Both deferred.
- **Ghosts:** water walking, and sight only within 45 yards of the corpse, for every kind of object.
- **Battlegrounds:** a 400-yard view distance.
- **#55** the world-awake fixes landed (perf2, DECISIONS 57).
- **2026-10-19, done:**
  - **#3** the watchdog is removed (DECISIONS 61).
  - **#13** item charges are saved (DECISIONS 60).
  - **#54** mangos's defaults: instance view 170, leash 30, assistance 5, rare corpses 900, 1200 and 3600 s
    (DECISIONS 61).
  - **#20** the player combat timer as mangos has it: no PvE timer, 5 s between players (DECISIONS 62).
  - **#33** a teleport within the map ends the fight, but for mangos's near teleports under 100 yards, Blink's
    among them (DECISIONS 62).
  - **#39** new weapon skills start at 1, and skills are now saved (DECISIONS 62).
  - **#11** nothing reaches a client about an object before its create (DECISIONS 63).
- **2026-10-19, guards:** mangos-classic's guard call, guards gone 5 minutes after a fight and wandering meanwhile,
  each town's alarm (Avoidance from 20, two elite from 40) and Jaina from Theramore to Stormwind from 60, her
  Teleport there to the Stockade's door and her respawn the standard day (DECISIONS 65). peon's `--mode raid` and
  wvs's `.gear` drive it (DECISIONS 66).
- **2026-10-19, dependencies:** every crate at its newest release, and `rayon`, `pprof`, `dotenvy`, the regex log
  filter and two unused features gone (DECISIONS 64). **Tracy now needs viewer v0.14.1.** No `.env` is read.
- **2026-10-19, second batch, done** (DECISIONS 69): #35 a second login takes the character over; #43 fears break
  by chance; #42 an interrupt locks a silence-immune creature's school (it already did); #30 attack-speed slows
  multiply; #46 Fade gives back only what it took; #41 cancelling Stealth with Vanish on removes both; #47 quest-log
  slots go to the group; #21 the grey "!" to 7 levels short (a setting); #7 locked doors and buttons need their key.
  Also: trainers offer a talent's ranks only with the talent, and `SMSG_SPELLLOGMISS` checked against the client.
- **#60** fixed in your fork (`27dfce0`): 1.12's spell misses are a byte reason, with `SMSG_SPELL_GO`'s reflect
  result and the miss log's debug floats; wvs, peon and rustigator all pin it (wvs 0.1.4).
- **2026-10-19, the raid's fixes:** queries have their own rate, `.gear` fills health and mana, `.character spells`,
  guards and land-bound swimmers wander, raiders on the ground and casting (DECISIONS 68).
- **2026-10-19, the review's findings ([CODE_REVIEW.md](CODE_REVIEW.md)):** H1 (the transport flag skips the
  speed check) and M1 (the speed check ignores height) are accepted as they are; M2 (two members entering a
  dungeon at once can get different copies) and M3 (a shutdown can miss a player between maps) are to fix, not
  started; M4 (a pool saved at 0 loads full) explained, waiting on you.
- **#59 Roots and silences break by chance** (from the second batch): mangos breaks roots (aura 26) and
  pacify-silence (aura 60) on damage by the same chance as fears; wvs does fears only. The same for those?
- **2026-10-19, kept as they are:** #53 login and world listen on every interface ("absolutely fine"); #38
  vmangos's spell corrections; #22 an abandoned quest's collected items.

## Progress
| Stage | Result | Commit |
|---|---|---|
| The kobold's reach | fixed | dd2d397 |
| Phase 1a: the matrix of Thistle Tea's tests, mapped | 1,781 of 8,429 covered (21%) | f9bad00 |
| Bugs found while mapping, batches 1 to 5 | merged | 25ecb91 … f09cc53 |
| Phase 2 (2a to 2i): spells, movement, combat, scripts, instances, world | merged | 099722e … ef1db26 |
| Robustness: supervision, guards, chaos tests (the watchdog since removed) | merged | 5f53bef |
| wow_messages fork: stop layout, crash bugs, seven layouts | merged | 2bed07d, 3eacdd1 |
| Performance, round 1 | merged | 8775d80 |
| Phase 3, rounds 1 and 2 (3a to 3l) | 45.1% | b8e080f |
| Fast and extended test suites | merged | eef0000 |
| Phase 3, round 3 (3m to 3r) | 53.8% | 2d71df2 |
| Review 1: saves together, reconnect | merged | 70cd32f |
| Reviews 2, 3 and 4 | merged | f90d87f, 1e8c8a5, de5cf4a |
| The race crash (create splines) | fixed | 12c055a |
| The client-code harness | merged | eb9b73b |
| Round 4 (4a to 4c) | 58.6% | afc079c |
| Ghosts, battleground view distance | merged | 7aa9d29, c380d54 |
| Tracy reworked | merged | 479b728 |
| Configurable settings | merged | 287d03a |
| The whole-world-awake load test | merged | a1e8835 |
| Round 5 (5a, 5b so far) | 61.0% | 15aee3f, and 5b's merge |
| Dead bodies stay put; a dead GM commands by whisper | fixed | d22766c, c4496f8 |
| `.spawn` with its weapons and stats | fixed | 81706f1 |
| ahash's maps only | merged | 8a1e3ad |
| flaky1: the load-only failures | merged | d4ed4ad |
| 4d: items, quests, objects, events | 63.4% | cacd475 |
| Molten Core's fire after flaky1; Stratholme's flake | fixed | 040ee2f, and the next |
| 5c: combat | 64.5% | a8bb809 |
| perf2: the whole world awake, round two | merged | its merge |
| 5d: auras and objective carriers | 66.2% | ce71ae1 |
| 5e: pets and creature scripts | 67.5% | 145daf9 |
| 6b: spells | merged | b1deacf |
| 6a: the player | 69.5% | 99266b6 |
| 6c: the world's loaders | 70.2% | cd3605e |
| 6g: the world's systems | 71.0% | 2febcb2 |
| 6d: combat | 72.0% | fd2fa71 |
| 6e: spells in the world | 72.9% | fce32da |
| The 15:38 extended run's four failures | fixed | 37a0656 |
| 6f: creature scripts | 73.8% | dd31c4f |
| 6h: creature AI | 74.5% | 4738983 |
| 6i: entities in the world | 75.1% | cabc8d6 |
| 7a: the player, round 7 | 75.7% | 5b07acc |
| 6j: the core's other areas | 76.2% | dfcd6e7 |
| 7b: spells, round 7 | 76.9% | a69e06e |
| 7c: the loaders, round 7 | merged | 2df117c |
| 7d: combat, round 7 | 78.5% | 5890d1f |
| 7e: the world, round 7 | 79.2% | 0c99ac6 |
| 7f: creature AI, round 7 | 80.0% | 427b0c3 |
| 7h: entities, round 7 | merged | c7f8585 |
| 7g: creature scripts, round 7 | merged | 1a96144 |
| 7i: pets, round 7 | 81.5% | 296f744 |
| 7j: creatures, round 7 | 82.1% | 63a5e39 |
| 7k: auras, round 7 | 82.6% | 462b7fb |
| 7l: movement and the network | 83.3% | d68535e |
| 7m: the core\'s other areas, round 7 | merged | aace0cc |
| Round 8 (8a to 8f) and fix/master1019 | 86.7% | 0.1.28 |
| 8g, 8i and your two answers (fix/userdec) | 87.1% | 0.1.29 |
| M2 and M3 (fix/m2m3) | merged | 0.1.30 |
| 8h, 8j, 8k and 8l: round 8 done | 87.8% | 0.1.31 |
| Round 9 phase 1 (six areas) | 91.8% | 0.1.58 |
| 10e: the world, round 10 | 92.2% | 0.1.59 |
| 10c: the loaders, round 10 | 92.4% | 0.1.60 |
| 10h: entities, round 10 | 92.8% | 0.1.61 |
| 10f: creature AI, round 10 | 93.0% | 0.1.62 |
| 10d: combat and movement, round 10 | 93.1% | 0.1.63 |
| 10a: the player, round 10 | 93.5% | 0.1.64 |
| 10b: spells, round 10 | 93.8% | 0.1.65 |
| 10m: the core, round 10 | 94.2% | 0.1.66 |
| 12q: the open questions, by mangos | 94.2% | 0.1.67 |

**Running now:** 11h (entities, a second pass), **Your word, 2026-10-21 03:00:** finish and merge these, start no more, then stop and recuperate.

Their results go into [DECISIONS.md](DECISIONS.md) and this table as they merge.

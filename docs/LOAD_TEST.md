# Load test

A rising load of questing players in one starting zone, on one machine, wvs and peon side by side (2026-12-09).
How far it goes, what slows down first, and whose load it is. Measured twice: as peon stood that morning (the first
pass), and again after the four fixes to peon the first pass pointed at (the second).

## The answers

- **The most bots this machine runs on time: about 1,500**, all humans questing in Northshire at real-time speed
  (the second pass). Up to 1,400 the bots' 50 ms ticks run within 13 ms of their time at p99; at 1,500 to 1,600
  about 40 ms late; past 1,600 more than a tick late, and it grows. The first pass stopped at about 550.
- **The limit is peon's CPU now.** Its 16 cores are full at about 1,550 bots. In the first pass it was a lock:
  peon ran late on 4 of its 16 cores, three quarters of its threads' time spent waiting for one mutex.
- **wvs is still not the limit, but it is nearer than the first pass said.** It kept 20 updates a second and
  disconnected nobody up to 2,400 players. Its update is 15 ms at p50 and 21 ms at p99 of the 50 ms tick at 1,300
  players, 25 ms and 35 ms at 2,000; the first single update over 50 ms came at 1,543 players (seven of the ramp's
  30,000, the worst 71 ms). It peaked at about 6 of its 16 cores and 183 MB a second out.
- **The split while both are on time (1,200 to 1,399 players): peon 13.1 cores (72%), wvs 5.1 cores (28%)**, 18 of
  the machine's 32. A bot costs peon about 10 ms of CPU a second there, a player costs wvs about 3.9 ms. Both
  grow with the crowd: at 500 players it is 5.5 ms and 2.6 ms.

## The second pass: after peon's fixes

What changed in peon (its `perf/hunt-lock` branch, on 0.1.56):

1. **The release build.** The first pass ran peon's `fast` profile (no link-time optimisation, 256 codegen
   units), which this report did not say: it takes about 40% more CPU (5.5 cores against 3.9 at 500 questing bots,
   same code, same ramp).
2. **`Hunt::standing` without the lock.** Every bot asks every tick whether the hunt has set off; it took the
   hunt's one mutex to read a time set once. Now a `OnceLock`.
3. **A crowd is not all friends.** `raid::situation` took in every living player of the bot's side within 40
   yards, sorted them and gathered each one's auras, once or more a tick. Now its group and the nearest 40 others.
4. **Each bot's quests behind their own lock.** The hunt held every bot's quest state and the pairs behind one
   mutex, and a questing bot held it through its whole choice (its upkeep and its pick of prey, both a pass over
   its view). Now a lock a bot; the pairs' own lock is held a call at a time.

Stack samples of the worker (`eu-stack`, 40 samples of its 16 runtime threads, at 900 questing bots) say what the
first pass could only guess at:

| | Waiting for a lock | Running | Parked (nothing to do) | peon's ticks late p50 / p99 ms |
|---|---|---|---|---|
| Before (release build, the lock) | 74% | 26% | 0% | 62 / 252 |
| After | 0% | 50% | 50% | 1 / 3 |

Before, of the waits: 54% in `Hunt::standing`, 15% at `Hunt::quest_choice`'s own lock, 26% at a lock taken in the
tick itself, the rest in the decision. After, what runs is the reader (over a third: a million packets a second
to take in), the friends about and the situation made of them (a seventh), the quests' upkeep and choice (a
seventh), and the rest of the tick.

The same ramp as the first pass, longer (2,400 bots over 1,440 s, 100 a minute; all 2,400 logged in on time):

| Players | Update p50 / p99 / max ms | Updates a second | wvs cores | Out MB/s | Packets in / out a second | peon cores | peon tick late p50 / p99 ms | Ping p50 / p99 ms | Movement p50 / p99 ms |
|---|---|---|---|---|---|---|---|---|---|
| 0-199 | 2.3 / 3.8 / 7 | 20.1 | 0.20 | 0.8 | 192 / 21 thousand | 0.29 | 1 / 2 | 0 / 0 | 9 / 14 |
| 200-399 | 3.5 / 5.5 / 7 | 20.0 | 0.59 | 4.8 | 591 / 114 thousand | 1.12 | 1 / 2 | 0 / 1 | 6 / 14 |
| 400-599 | 5.0 / 7.7 / 11 | 19.9 | 1.31 | 15 | 1,114 / 328 thousand | 2.73 | 1 / 2 | 0 / 4 | 4 / 14 |
| 600-799 | 7.1 / 10.5 / 13 | 20.0 | 2.20 | 29 | 1,645 / 643 thousand | 4.96 | 1 / 2 | 0 / 1 | 3 / 14 |
| 800-999 | 9.5 / 14.0 / 17 | 20.0 | 3.15 | 45 | 2,162 / 1.01 million | 7.49 | 1 / 3 | 0 / 10 | 3 / 16 |
| 1,000-1,199 | 12.1 / 17.5 / 20 | 19.7 | 4.14 | 64 | 2,669 / 1.47 million | 10.44 | 1 / 5 | 0 / 13 | 3 / 20 |
| 1,200-1,399 | 14.7 / 21.3 / 26 | 19.9 | 5.06 | 87 | 3,193 / 2.02 million | 13.13 | 2 / 10 | 1 / 14 | 5 / 26 |
| 1,400-1,599 | 19.3 / 35.0 / 51 | 19.8 | 4.79 | 114 | 3,722 / 2.67 million | 14.98 | 4 / 29 | 2 / 27 | 14 / 51 |
| 1,600-1,799 | 21.6 / 30.1 / 42 | 20.0 | 6.00 | 143 | 4,255 / 3.37 million | 15.85 | 15 / 87 | 12 / 89 | 24 / 95 |
| 1,800-1,999 | 25.4 / 35.4 / 55 | 20.0 | 5.78 | 171 | 4,725 / 4.07 million | 15.79 | 29 / 127 | 30 / 133 | 39 / 133 |
| 2,000-2,199 | 25.4 / 33.1 / 71 | 19.9 | 5.57 | 183 | 4,712 / 4.46 million | 15.86 | 46 / 158 | 46 / 166 | 47 / 162 |
| 2,200-2,400 | 25.3 / 36.8 / 57 | 20.0 | 4.19 | 164 | 4,386 / 4.14 million | 15.75 | 45 / 141 | 45 / 154 | 48 / 150 |

The knee, 50 players a row:

| Players | Update p50 / p99 ms | wvs cores | peon cores | peon tick late p50 / p99 ms | Ping p50 / p99 ms | Movement p50 / p99 ms |
|---|---|---|---|---|---|---|
| 1,300-1,349 | 14.8 / 21.1 | 5.24 | 13.41 | 2 / 12 | 1 / 14 | 5 / 27 |
| 1,350-1,399 | 15.8 / 22.1 | 5.39 | 13.89 | 2 / 13 | 1 / 16 | 6 / 29 |
| 1,400-1,449 | 17.1 / 25.2 | 5.19 | 14.45 | 3 / 17 | 1 / 17 | 8 / 35 |
| 1,450-1,499 | 18.4 / 29.2 | 4.93 | 14.99 | 3 / 21 | 2 / 22 | 10 / 38 |
| 1,500-1,549 | 23.6 / 39.6 | 3.76 | 14.79 | 5 / 45 | 3 / 38 | 18 / 67 |
| 1,550-1,599 | 19.7 / 30.4 | 5.26 | 15.70 | 6 / 39 | 4 / 32 | 15 / 54 |
| 1,600-1,649 | 20.6 / 31.6 | 5.66 | 15.82 | 10 / 58 | 7 / 52 | 20 / 71 |
| 1,700-1,749 | 22.0 / 29.3 | 6.17 | 15.86 | 17 / 92 | 15 / 96 | 26 / 100 |

The two passes side by side, peon's cores and how late its ticks ran at p99:

| Players | First pass | Second pass |
|---|---|---|
| 400-599 | 3.7 cores, 5 ms | 2.7 cores, 2 ms |
| 600-799 | 4.1 cores, 182 ms | 5.0 cores, 2 ms |
| 1,000-1,199 | 4.4 cores, 598 ms | 10.4 cores, 5 ms |
| 1,400-1,599 | 4.9 cores, 918 ms | 15.0 cores, 29 ms |
| 1,600-1,799 | 5.1 cores, 1,024 ms | 15.9 cores, 87 ms |

What it says:

- **peon scales to its cores now**, and then stops: full at about 1,550 bots (its own rule, CPU over 85% of its
  cores, first held at 1,347). A bot still costs more the bigger the crowd, 5.5 ms of CPU a second at 500 bots and
  10 ms at 1,300, most of it taking in the crowd's movement: 2,000 packets a second a bot at 2,000 players.
- **Standing bots cost a third of what they did:** 1,000 bots standing at the start, 750 to 999 of them in, 2.1
  cores against 6.1 (both release builds).
- **wvs under bots that act on time works harder than the first pass showed.** At 1,600 to 1,799 players its
  update is 21.6 / 30.1 ms against 16.8 / 24.4 ms, and it sends 3.4 million packets and 143 MB a second against 2.3
  million and 102 MB: the first pass's bots, up to a second late, did less. A line through the on-time rows (400
  to 1,399 players) puts the update's p99 at 50 ms at about 3,000 players, not 3,500. From 1,500 on, visibility's
  refresh budget has work waiting (2,326 objects at the most) and single updates pass 50 ms.
- **What is left, cheapest first:** the machine's cores are split 16 and 16, and wvs never used more than 6.2
  while peon wants more than 16 (`peon run --server-cores` and `--peon-cores` move the line); Northshire on more
  than one worker; and the packets a bot takes in, which is the protocol's own cost in a crowd (71% of them other
  players' movement, 44 bytes each, each relayed to everyone in sight).

The command, in peon, with `target/release/peon`:

```sh
peon run start --zone northshire --guide <guide.bin> --life --speed 1 --no-build \
    --bots 2400 --ramp 1440 --hunt-secs 1500 --results <dir> \
    -- --race human --hunt-start staggered
```

## The first pass

As peon stood before the fixes above, and on its `fast` build: about 550 bots on time, peon late on 4 of its 16
cores, wvs measured under bots that acted late. Kept as it was written, but for the notes that the second pass
bears out or corrects.

### How it was run

| | |
|---|---|
| Machine | AMD EPYC 9R14, 32 cores (one thread a core), 123 GB RAM, Linux 6.12; other work on it (load average 2 to 7 before the first run) |
| wvs | `c0ec54a1` (0.1.150), release build, cores 0-15, loopback, a fresh characters store, the real world loaded |
| peon | `f45572b` and the course-keeping changes not yet committed (0.1.56 since), its `fast` build, one worker, cores 16-31 |
| Bots | all human (Mage, Paladin, Priest, Rogue, Warlock and Warrior, about a sixth each), fresh at level 1, questing Northshire Valley by peon's guide, each from the moment it is in the world |
| Speed | 1x: a 50 ms map tick is 50 ms of the clock |
| Load | 2,000 bots asked for over 1,200 s, evenly: 100 a minute |
| Measured | wvs's `WVS_STATS_FILE` line a second (every update's time, CPU seconds, RSS, bytes and packets) and peon's worker interval every 5 s (CPU, how late the bots' ticks ran, latencies as a bot sees them) |

```sh
# in peon
peon run start --zone northshire --guide <guide.bin> --life --speed 1 \
    --bots 2000 --ramp 1200 --hunt-secs 1320 --results <dir> \
    -- --race human --hunt-start staggered
```

Two things differ from "40 bots, then 100 more each minute":

- `peon run` has one linear ramp, no steps. The bots arrive evenly from none, 100 a minute, so 40 are in after 24 s
  and each minute adds 100, without the plateaus a stepped load would have.
- Once peon ran late its logins slowed too (60 a minute by the end), so 1,794 of the 2,000 were in when the run
  ended at 22 minutes.

`--hunt-start staggered` matters. The default, `together`, has every bot stand at the start until the whole ramp is
in; the first attempt at this test ran that way and measured standing bots for 30 minutes ("The run that stood
still", below).

### The slowdown, by players online

Each row is the part of the ramp with that many players in the world. "peon tick late" is how late the bots' 50 ms
ticks ran; ping and movement are as a bot sees them (its `CMSG_PING` to the pong; its movement to another bot's
receipt of it), so past the knee they are mostly peon's own lateness.

| Players | Update p50 / p99 / max ms | Updates a second | wvs cores | Out MB/s | Packets in / out a second | peon cores | peon tick late p50 / p99 ms | Ping p50 / p99 ms | Movement p50 / p99 ms |
|---|---|---|---|---|---|---|---|---|---|
| 0-199 | 2.3 / 3.8 / 8 | 20.1 | 0.20 | 0.8 | 190 / 21 thousand | 0.44 | 1 / 2 | 0 / 0 | 8 / 14 |
| 200-399 | 3.5 / 5.5 / 7 | 19.9 | 0.57 | 4.5 | 567 / 108 thousand | 1.64 | 1 / 2 | 0 / 1 | 6 / 15 |
| 400-599 | 5.1 / 7.8 / 11 | 20.0 | 1.25 | 14 | 1,076 / 323 thousand | 3.74 | 1 / 5 | 0 / 4 | 5 / 15 |
| 600-799 | 7.3 / 10.6 / 13 | 20.0 | 2.15 | 28 | 1,611 / 636 thousand | 4.12 | 46 / 182 | 34 / 180 | 40 / 172 |
| 800-999 | 9.5 / 14.0 / 17 | 20.0 | 2.90 | 42 | 1,996 / 952 thousand | 4.16 | 94 / 373 | 101 / 406 | 74 / 340 |
| 1,000-1,199 | 11.5 / 16.6 / 20 | 19.9 | 3.57 | 56 | 2,273 / 1.27 million | 4.37 | 152 / 598 | 176 / 647 | 116 / 541 |
| 1,200-1,399 | 13.3 / 18.9 / 23 | 19.8 | 4.26 | 70 | 2,543 / 1.57 million | 4.57 | 203 / 795 | 238 / 860 | 154 / 705 |
| 1,400-1,599 | 15.2 / 22.1 / 25 | 19.9 | 4.93 | 88 | 2,802 / 1.97 million | 4.87 | 279 / 918 | 315 / 1,016 | 199 / 811 |
| 1,600-1,794 | 16.8 / 24.4 / 28 | 20.0 | 5.40 | 102 | 3,009 / 2.30 million | 5.09 | 348 / 1,024 | 373 / 1,065 | 236 / 909 |

The knee, 50 players a row:

| Players | Update p50 / p99 ms | wvs cores | peon cores | peon tick late p50 / p99 ms | Ping p50 / p99 ms | Movement p50 / p99 ms |
|---|---|---|---|---|---|---|
| 450-499 | 4.7 / 7.1 | 1.11 | 3.51 | 1 / 4 | 0 / 3 | 5 / 15 |
| 500-549 | 5.4 / 7.4 | 1.38 | 4.20 | 1 / 5 | 0 / 5 | 4 / 16 |
| 550-599 | 6.0 / 8.7 | 1.61 | 4.28 | 10 / 60 | 5 / 57 | 12 / 63 |
| 600-649 | 6.5 / 9.4 | 1.84 | 4.13 | 26 / 110 | 16 / 103 | 25 / 110 |
| 650-699 | 7.1 / 10.6 | 2.05 | 4.13 | 38 / 150 | 26 / 141 | 34 / 141 |
| 700-749 | 7.7 / 10.6 | 2.27 | 4.12 | 49 / 207 | 39 / 190 | 43 / 197 |

peon's own rule calls an interval saturated when its ticks are over 100 ms late at p99 (or its CPU over 85% of its
cores): the first such interval came at 622 players online. Two shorter runs with steeper ramps (1,000 bots over
300 s, 900 over 180 s) put it at 691 and 737, the ticks late from 600 on in both: a steeper ramp reaches a given
count with fewer bots yet out in the fields.

What a player would feel, while the bots are on time: nothing. Up to 549 players a movement reaches another client
in 5 ms at p50 and 16 ms at p99 (the server's 10 ms broadcast window), a ping comes back within 5 ms, and the map
spends 5 of its 50 ms on an update. Past that the figures in the last three columns are the load tester's lateness,
not the server's: the server's own clock, the update time, stays under half its budget to the end.

### Whose load it is

| Players | wvs cores | peon cores | wvs share | wvs CPU a player (ms/s) | peon CPU a bot (ms/s) |
|---|---|---|---|---|---|
| 100-199 | 0.28 | 0.69 | 29% | 1.9 | 4.6 |
| 300-399 | 0.69 | 2.05 | 25% | 2.0 | 5.9 |
| 500-549 | 1.38 | 4.20 | 25% | 2.6 | 8.0 |
| 1,000-1,099 | 3.39 | 4.33 | 44% (peon late) | 3.2 | 4.1 |
| 1,700-1,794 | 5.49 | 5.14 | 52% (peon late) | 3.1 | 2.9 |

- While both are on time peon costs three times what wvs does, and a bot costs more the bigger the crowd (4.6 to
  8.0 ms of CPU a second from 150 to 525 bots): each bot weighs every player and creature it can see, every tick.
- wvs's CPU is mostly sending. At 900 players (a thread sample of 10 s): 1.0 cores in user code and 2.2 in the
  kernel, spread evenly over its 16 runtime threads at under 0.2 of a core each. The map's own thread is a small
  part: 17 ms of each 50 ms at 1,700 players (visibility 3.0 ms an update, values 1.4, batches 1.2 over the run).
- What grows fastest is what wvs sends: 21 thousand packets a second at 100 players, 2.3 million at 1,700, about 770
  out for each one in. That is 102 MB a second, 58 kB a player: on loopback it costs
  CPU, on a real network it is 0.8 Gbit/s.
- Memory is not in it: wvs's RSS was 1.5 to 2.3 GB throughout (it falls as idle tiles are let go). peon's was not
  measured.

### Where the limits are

**peon, at about 550 bots: a serial part, not CPU.** Past the knee its 16 runtime threads are each 28% to 32% busy
(a thread sample at 900 bots: 4.5 cores of user time and 0.5 of kernel, 1,500 to 2,000 voluntary context switches a
second a thread), none of them full, while the ticks run hundreds of milliseconds late. Threads that sleep while
work is waiting are threads waiting for each other. The likely place is the hunt's one mutex (`Hunt`'s `inner`,
taken in `Hunt::quest_choice`, `src/worker/hogger/questing.rs`), held through a questing bot's choice of what to do
whenever it is not in a fight, 20 times a second a bot: at 550 bots that is 11,000 holds a second, and 90 µs each
fills a second. This was read off the code and the thread counters (the machine's `perf_event_paranoid` is 2,
which shuts out a sampling profiler without root); stack samples since bear it out, and add `Hunt::standing`, which
took the same lock every tick (the second pass). More workers would go round it, but peon runs Northshire on one
worker (`--workers 4` is refused: the orchestrator does not coordinate it yet).

**wvs, not reached.** A straight line through the table puts the update's p99 at 50 ms at about 3,500 players, its
p50 at about 5,000, and its CPU at 16 cores at about 4,700. The bots were late over most of that range (a bot sent
2.3 packets a second at 550 players, 1.7 at 1,750), so the true lines are somewhat steeper, and what wvs sends
grows faster than the players do. The run that stood still gives one harder point: 2,848 players setting off within
seconds of each other cost an update of 18 ms at p50 and 31 ms at p99, still 20 a second.

For comparison, the movement drill of 2026-10-21 ([PERFORMANCE.md](PERFORMANCE.md)) broke at about 1,000 players
running in step in one 60-yard disc. Questing players spread over the valley, and the visibility and outbound work
since then is in this build, so the two are not the same question.

### The run that stood still

The first attempt (3,040 bots over 1,800 s, peon's default `--hunt-start together`) had every bot wait within 12
yards of the start until all were in. For 31 minutes it measured standing players, then all of them setting off at
once. Not the test asked for, but it has three things in it:

- **Standing players cost wvs next to nothing:** 2,700 online at 0.43 cores, update p50 5.5 ms and p99 19 ms,
  1.6 MB a second out, 1.9 GB RSS.
- **Standing bots cost peon a great deal.** Its CPU went with the square of the crowd (0.4 cores at 150 bots, 1.8 at
  350, 7.5 at 760), filled all 16 of its cores at about 1,100 bots, and its ticks ran 0.3 s late by 2,700. Here it
  did use every core: nothing serial, only each idle bot looking over every other each tick.
- **The herd:** 2,848 players moving off together. wvs: update p50 18 ms, p99 31 ms, max 35 ms, 19.9 updates a
  second, 6.9 cores, 276 MB and 7.1 million packets a second out, the biggest queue for one client 186 kB, nobody
  disconnected. peon: ticks 0.8 s late at p50, 1.4 s at p99.

### What to make of it

1. To load wvs harder than 550 on-time players in one zone, peon has to change first: the hunt's shared state out
   from under one lock (or Northshire coordinated across workers), and an idle bot's look at its neighbours made
   cheaper than one pass over all of them a tick. (Done: the second pass.)
2. For wvs the next cost to watch is the outbound path, not the map's thread: at 1,700 questing players the map uses
   a third of its tick, while sending takes 5 cores and 0.8 Gbit/s.
3. The numbers above 600 players describe wvs under bots that act late. They are a floor for wvs's cost, not its
   measure.

### Caveats

- One run of each kind, on a machine doing other work.
- Loopback: no network latency, loss or bandwidth limit.
- One zone and one race, on purpose: the densest case for a starting area. A mix of races over six starting zones
  would spread the same players and cost less on both sides.
- peon was built from a working tree with changes not yet committed, in both passes, and in the first with its
  `fast` profile.
- The thread samples are from a shorter run (900 bots over 180 s), not the main one.

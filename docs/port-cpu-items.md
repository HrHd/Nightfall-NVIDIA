# The four CPU items from VI-BR-PORT, ranked into our list

Written 2026-11-28 against `D:\Vi\nightfall` @ e446866 (plus uncommitted work) and
`D:\Vi\br` (edsuuu/VI-BR-PORT, read-only). Nothing here is applied; no build was made.

Source of the four: `edsuuu/VI-BR-PORT` README §"What this fork adds" (rows
`VICTORY_CARD_COMPARE_EVERY`, `VICTORY_CARD_TOUCHED`, `VICTORY_THIN` + `VICTORY_THIN_BAKE`)
and `Itsbatt/victory-unified` README (descriptor liveness: "Safe descriptor lifetime",
commit `768735a` / `flush_idle_heaps()`). Their own `docs/BENCHMARKS.md` is the only
measurement: one 4060 Ti 8 GB, i7-13700K, self-reported, one run a row, noise ±1.5 fps.

Our frame is not theirs. Ours (`docs/measured-on-this-machine.md`): 71.7 ms, card 47 ms
busy (66 %), preparing 44.7 ms of which copies 18.8 ms and copy-back 18.5 ms; the 4060 Ti
run they measure has a 13700K behind it and 1,652 MB of compares a frame against their
2,373 MB. So both the CPU share they quote (5.4 % of the submitting thread) and the
compare volume are *larger* here on a 5700X, and the frame is balanced, which changes
what each item is worth.

## What our tree already carries

| Their thing | Here |
|---|---|
| `VICTORY_CARD_TOUCHED` (11135bf) | **merged**, off by default (`shadow.rs:315-362`, `690-727`, `4255`), credited in the comment. Our merge dropped their `TOUCHED_ALL` fallback: `4255-4259` pushes only `if let Some(me)`, so a copy whose `me` is unset has its CPU-side writes silently unswept instead of forcing one full look. |
| `VICTORY_THIN` (c354528's base) | in, on by default in `scripts/play-nvidia.ps1:35` (`list/thin.rs`, `list.rs:571`). **No `VICTORY_THIN_BAKE`** → the out-of-order bake we run with every launch is the noise-on-clothes bug. |
| `VICTORY_CARD_COMPARE_EVERY` (bd9a382) | absent; no `host/heat.rs`, no `Book`, no `chosen_parts`. Compare reads whole every submission. |
| descriptor/unmake deferral (unified `768735a`) | absent. `flying()` exists (`host.rs:2769`) but is only used by `late_blocked`; `HostHeap::unmake` (`descriptor/host.rs:2395`) writes nulls into the live heap at record time. |

## Their commits, as they are

```
$ git show --stat bd9a382 11135bf c354528

bd9a382  gpu: a declared range is read whole by a compare once in so many submissions,
         its hot pieces between (VICTORY_CARD_COMPARE_EVERY=<D>; off by default)
 crates/victory-gpu/src/host.rs      |  44 ++++
 crates/victory-gpu/src/host/heat.rs | 108 ++++++++++++++
 2 files changed, 152 insertions(+)

11135bf  gpu: copies in the card's memory whose CPU side changed can be taken from a list
         (VICTORY_CARD_TOUCHED=1; off by default)
 crates/victory-gpu/src/shadow.rs | 158 ++++++++++++++++++++++-----
 1 file changed, 148 insertions(+), 10 deletions(-)

c354528  gpu: bake draws of written-down lists are translated at the title's call
         (VICTORY_THIN_BAKE, 2 by default)
 crates/victory-gpu/src/draw.rs       |  15 +-
 crates/victory-gpu/src/list/thin.rs  | 298 ++++++++++++++++++++++++++++++++++---
 crates/victory-gpu/src/pipeline.rs   |   8 +
 3 files changed, 298 insertions(+), 23 deletions(-)
```

Each is switch-off-by-default except the bake, which defaults to 2 *once thin is on*.
bd9a382 needs the relay (`lean_on` = `every().is_some() && relay() && !heat_on()`).

## Ranking

Our list is `docs/findings.md` §"What is next" 1-5 with `measured-on-this-machine.md`
§"Where the frame goes now" (card 47 ms / preparing 44.7 ms). The four enter as follows;
R-numbers are the merged order.

| R | Item | Where it sits | Effort | Confidence |
|---|---|---|---|---|
| **R1** | **`VICTORY_CARD_TOUCHED`: finish the merge, then flip it** | the 5.4 % of the submitting thread they quote comes straight out of our 18.8 ms "copies" (≈2 ms) and is a one-line source change plus an env word | XS | theirs is a real profile (run `prisao-s-pfs`); the fallback bug is ours, found by reading |
| **R2** | old #1: split one submission over two threads in a row; ask for the next while this one is sent; view the card's buffers where fills copy them | the prep wall itself | L | unchanged |
| **R3** | **`VICTORY_CARD_COMPARE_EVERY=30`** | card read volume: 1,652 MB → ~330 MB, ~5-6 ms of our 47 ms busy, plus fewer results-area settles; it is a *card* win that only pays when R2 lands too | M | strongest number in their BENCHMARKS (2,373→470 MB, 9.88→1.83 ms) and the only one with a stated worst case (a write lands ≤D submissions late) |
| **R4** | old #2: small-buffer copies in the card's own memory; passes that run for nothing without rays | card | M | unchanged |
| **R5** | **descriptor/heap writes deferred while anything is in flight** | stability; ours has the exposed path (`unmake` at record, `unmake_stale` on the same heaps) and no symptom yet | S | unified moved its crash window 49 min → 58 min and calls it the MMU-fault fix |
| **R6** | **`VICTORY_THIN_BAKE` (2)** | picture: the noise on clothes/tattoos we take with `VICTORY_THIN=1` in every launch; costs title-thread ms, buys no fps | S | c354528 is their fix for exactly that; they still see it in 1 launch in 3 |
| **R7** | old #3: stalls while pipelines are made | stalls | M | unchanged |
| **R8** | old #4: outdoor flicker, one indirect record eating a list's budget | picture | S | unchanged |
| **R9** | old #5: memory, 40-46 GB private | memory | M | unchanged |

Not taken from their README: `VICTORY_CARD_COMPARE_HOT` (the per-piece book). Their own
BENCHMARKS loses 1.9 fps in the prison to it (23.4 against 25.3) and adds 30-50 ms of
preparing in the opening; R3 is the same idea without the book. `VICTORY_PORT_GUARD` /
`VICTORY_PORT_JOURNAL` are adjacent to R2, not to these four.

---

## R1 — `VICTORY_CARD_TOUCHED` (11135bf), finish then flip

**Shape.** `Shadow::Card` gains `me: OnceLock<Weak<Shadow>>`; `card_joins` sets it and
pushes into `CARDED`; the mark-up path (`card_changed_*`) does
`if !card.touched.swap(true, AcqRel) { push me onto TOUCHED, else set TOUCHED_ALL }`;
`card_dirty` becomes `card_dirty_from(sent_as, toggle)` which takes `TOUCHED` under its
lock, sorts the result by `shadow.start` (so callers see the same order as the full look),
and falls back to the full `CARDED` scan whenever `TOUCHED_ALL` is set (and clears it and
`TOUCHED` before doing so). With the switch off, the old look at every copy.

**How it lands here.** Already landed; two things to do:

1. Restore the fallback at `shadow.rs:4255-4259`:
   ```rust
   if !card.touched.swap(true, Ordering::AcqRel) {
       match card.me.get() {
           Some(me) => TOUCHED.lock()...push(me.clone()),
           None => TOUCHED_ALL.store(true, Ordering::Release),
       }
   }
   ```
   Without it, any copy that reaches `card_changed_runs` before `carded()`/`card_joins()`
   has set `me` loses its writes for that submission: `card_dirty` never sees it and no
   full look happens. `carded()` already re-pushes a copy that was touched while it was
   being made (`357`), which covers the normal window but not a failed `me.set`.
2. Gate it: `-More @{VICTORY_CARD_TOUCHED='1'}` on `scripts/play-nvidia.ps1`'s set, four
   interleaved arms, and read the frame line's `copies` ms plus the `COPIED`-side stats.
   Accept on ≥5 % of preparing, not on fps alone.

**Risks.** A missed push is a stale texture/buffer with no counter of its own, so the
gate needs the picture and `upcheck` on at least once. `TOUCHED` is locked inside a
copy's `dirty` lock and inside `CARDED`, as upstream (`shadow.rs:4247-4258`) — keep that
order. Nothing here interacts with the relay, so it is orthogonal to R3.

## R3 — `VICTORY_CARD_COMPARE_EVERY` (bd9a382)

**Shape.** `host/heat.rs` gains `every()` (the env, `>0`), the `Lean` struct
(`whole: HashMap<(copy, first, pieces), submission>` and `changed: HashMap<copy, HashMap<piece, submission>>`),
`Lean::plan(number, every, span, copy, first, pieces) -> Option<Vec<bool>>` (every D-th
call returns `None` = read whole and prunes entries older than `4*span`; between, a
`Vec<bool>` with the pieces found in the last `span` submissions), `Lean::found`, and
`lean_line` stats. `host.rs` gains `lean_on()`, a `static LEAN: Mutex<Option<Lean>>`, a
pass in `card_before` after the relay/gather decisions that replaces `chosen[i]` with
`lean.plan(..)` for twin copies, `lean.found(..)` per changed piece where the results
are read, and `heat::lean_line` in the frame line. Because `chosen` can be
`Some(vec![false; n])`, the compare record runs through `chosen_parts()` which reshapes
the span into `CardSpan`s of consecutive chosen pieces (first/pieces/skew), each getting
its own `at` and `compared` flag.

**How it lands here.** Ours has no `Book` and no `chosen`, so the splice is wider than
theirs:

- New `crates/victory-gpu/src/host/heat.rs` = only `every()`, `hot_span()` (default 90)
  and `Lean` + its test from the commit; skip `deadline()`/`Book`.
- `card_before` (`host.rs:4270`): `lean_on()` and `LEAN`; the `LEAN` lock is taken
  **after** `QUEUE_ORDER` and `CARD_WORK` (`4283`, `4297`), as their comment requires.
- `chosen_parts` verbatim (their `host.rs:2758-2782`); ours has the same `CardSpan`
  (`shadow.rs:865-876`) and `card_piece`.
- The declared-range loop (`host.rs:4429-4457`) becomes: per range, `chosen_parts` when
  the submission `flown` and lean chose, else the range; `at` and `compared` move inside
  the parts. `work.taken` then counts only chosen pieces, which also relaxes
  `card_results_low` (`4529`).
- Fetch side: skipped pieces are simply absent from `plan.ranges`, so both the relay
  path (`4644-4651`) and `card_back` (`5046-5055`) already do the right thing; nothing
  reads `differs` past `work.taken`.
- `plan.number`: add the field and fill it at `4417` from `STARTED` (or the
  `this_submission` at `5573`), and call `LEAN.lock().found(id, piece, number)` beside
  `picked_found` in `relay_card_back` and in `card_back` for the non-flown case.
- `CARD_STATS[2]` (`4679`, `5057`) already sums `r.span.pieces` per range = the pieces
  actually compared; `heat::lean_line` goes in the `CARD_PASSES` block (`8684-8691`).

**Why it is safe here.** A skipped piece keeps its stored hash, so a later compare still
finds what a shader wrote; the whole compare every D submissions is the bound (≤30
submissions, about a frame) and our relay already lands flights out of order with numbered
sends. No flight waits, unlike `COMPARE_HOT`'s `Book::hold`.

**Risks.** Two are ours alone. (a) Our sends rehash every piece they send (`4371-4404`,
mode 0). A piece that the title just wrote and that the compare then skips has its hash
taken *with* this submission's bytes, so a shader write to it in the same submission is
not flagged until the next whole compare — the same delay their worst case states, but
we reach it by two paths (skip and rehash), so the gate must include a run with
`VICTORY_CARD_REHASH_RUNS=0` if the picture shows late writes on dynamic buffers.
(b) `picked` ranges (our `crate::picked::lands()`, not just diagnostics) would be planned
too; their `chosen` covers them. Keep them out of the lean (`if *twin && !r.picked`) so
picked findings stay same-submission.

## R6 — `VICTORY_THIN` + `VICTORY_THIN_BAKE` (c354528)

**Shape.** `draw::bake_shader` (the `s.shader.bakes` flag or the 4 `BAKE_PIXEL_SHADERS`
hashes) and `draw::bake_pipeline(pipeline)` = `early_budgets().1 > 0 && shaders_any(..)`;
`pipeline::shaders_any(this, f)`. In `thin.rs`: `in_order()` (0/1/2, default 2),
`bakes(pipeline)`, `Front.here`, `LIVE: Vec<Weak<Recording>>`, `Inner.handed/translated/waiters`,
`Recording::caught_up/translate_one/translate_on/translated`, and a hand-written
`set_pipeline` wrapper that calls `front(this).bound(bakes(pipeline))` **before** writing
the bind down. `Front::begin` and `Front::hand_over`/`Front::put` route through `here`:
while a bake pipeline is bound the words are translated at the title's call, after
`caught_up()` on this recording (and, at 2, every other live one); binding another
pipeline turns it off. `STATS[4]` counts bake draws done so, `STATS[5]` the waited µs,
both in the thin line.

**How it lands here.** Mechanically our `thin.rs` is the pre-c354528 file almost line for
line: `begin` (`90`), `put` (`98`), `put_with` (`110`), `hand_over` (`133`), `close`
(`152`), `Inner` (`190`), `run` (`232`), `plain!` (`396`), `recording`/`BACKS` (`163-173`),
`MINE` table (`800`-ish), tests (`859`). So the commit ports as a diff, with five deltas:

- `put_with` (our blob-carrying variant, `110-131`) needs the same `here` branch as `put`;
  upstream has no such method and would otherwise translate blob records a chunk late.
- `SET_PIPELINE set_pipeline = super::set_pipeline` (`431`) becomes `put_pipeline`, and a
  hand-written `extern "system" fn set_pipeline` goes beside `list_close` (`507`) because
  the `plain!` macro emits the recorder only.
- No `Shader.bakes` flag here: use the four hashes as they are, and take the 51
  `PS_DecorationBlend_*`/`PS_BakeDecorations_*` names from their `10ac68f9` or the
  cutscene faces stay black.
- `pipeline::shaders_any` is new (6 lines, beside `host_pipeline` at `pipeline.rs:452`)
  over the existing `pipeline(this).shaders` (`pipeline.rs:411`).
- Our tests use `tests::translate` and `tests::BAKE`; their `#[cfg(test)]` fork of
  `bakes()` is needed because `draw::bake_pipeline` is Windows-only machinery.

**Risks.** It puts the *title's* thread into `translate()` for every bake draw: their own
opening row is 7-8 ms of extra preparing with the `COMPARE_HOT` book, and the bake's wait
is `STATS[5]`, i.e. title-thread stall. A frame has a handful of bake draws, so it is
milliseconds, not tens — but measure preparing, not fps. It is a picture fix with a real
cost; do not bundle it with R3 in one arm.

## R5 — descriptor and heap writes deferred while anything is in flight (unified `768735a`)

**Shape.** `HostHeap::unmake`/the `made`-path check `crate::host::flying()`; when true they
record `(heap, index, key)` in a static queue instead of writing the shader-visible heap,
and `Host::sweep()` calls `flush_idle_heaps()`, which replays them (re-taking
`made.lock(index)` and re-checking `made.get(index) == Some(key)`) only when the GPU is
idle. The `made`/`quick_is` bookkeeping still moves immediately, so nothing re-makes a
slot for itself.

**How it lands here.** We have `flying()` (`host.rs:2769`) and `sweep()` (`416`, called
from `5559`/`5568` only when `!behind`). The writes to defer are `unmake`
(`descriptor/host.rs:2395-2411`), `unmake_stale` (`2416-2426`), `mirror`'s `quick_is` +
`make_twinned`/`null_for`/`put` block (`3179-3194`), plus the `FLIPS` replay in
`texture_slots_flip` (`2306`). The cleanest flush point is *not* a timer: after
`let behind = late && flying();` at `5571`, when `behind` is false, call
`descriptor::host::flush_deferred()` before anything of this submission is recorded; keep
the `sweep()` call too for the idle path. Guard the whole thing on `late()` so synchronous
mode is untouched.

**Risks.** The descriptor bytes are read at *execution*, so any write between record and
run is the hazard: that includes `FLIPS`, which already defers to "the submission
finished" but not to "the card is idle". While a slot is deferred its old view keeps
showing — harmless (that is what `keep_views` wants) but it means `VICTORY_SLOT_CHECK`
and `book::check` can see a heap whose bytes disagree with `made`, so skip the check or
note the skew while gating. No fps claim: gate on device-removal count over long runs.

## Ordering

R1 → R2 (R1's env flip rides the first arm of the prep work) → R3 → R4 → R5 (fold into R2's
tree if it lands there) → R6 → R7-R9. R3 and R6 must not share an arm: R3 is card time,
R6 is title-thread time and picture, and their sum on a balanced frame reads as noise.

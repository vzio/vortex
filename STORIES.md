# Ten functions, told by their steps

Read each one first, then ask yourself what it does. The answers
are further down, all together, so that you don't see them by
accident.

**What you see here isn't the story that I was to test.** That one,
a few rows that leave out what matters less, was wrong too often: 20
of the first 30 misled somebody who trusted them. This is what I'd
build instead: *every* step has its place. What's shut says after `→`
what is heavy in it and whether it leaves the function, `+9` says how
many steps are inside, and `l` opens it. `·2` are small calls in the
row that aren't shown. No sentence here was written by me or an AI:
a program made the rows from the syntax tree.

Three of the ten are ugly on purpose (8, 9 and 10).

## 1. `AddCollabByUsernameAndRepo`

soft-serve · 22 lines

```text
username = strings.ToLower(username)
ValidateUsername(…) · if err != nil → return err
repo = utils.SanitizeRepo(repo) ·1
tx.ExecContext(ctx, query, level, username, repo)
→ return err
```

**Do you know what this does?**

## 2. `perform`

outline · 24 lines

```text
user, team = Promise.all(…) ·2
if !user || !team
  → return
if event.name === "users.create" && user.isInvited
  → return
new WelcomeEmail(…).schedule(…)
```

**Do you know what this does?**

## 3. `singletons`

beets · 34 lines

```text
for item in lib.items([*query, "singlet… limit=limit):
  if not item.mb_trackid
    self._log.info(…)
    → continue
  if not self.is_beatport_track(item)
    self._log.info(…)
    → continue
  if trackinfo := self.beatport_plugin.track_for_id(i…
    lib.transaction()
    TrackMatch(…).apply_metadata(…) ·1
    apply_item_changes(lib, item, move, pretend, …)
```

**Do you know what this does?**

## 4. `parse_date`

jq · 40 lines

```text
if !parse_year(s, &year)
  → return 0
if scan_eat(s, '-')
  *extended = 1
  if scan_designator(s, 'W')
    → return scan_digits(s, 2, &week) && scan_eat(s, … ·1
  which scan_count_digits(s)?
    3
      → return scan_digits(s, 3, &yday) && ordinal_to… ·1
    2
      → return scan_digits(s, 2, &mon) && scan_eat(s,… ·1
    otherwise
      → return 0
*extended = 0
if scan_designator(s, 'W')
  → return scan_digits(s, 2, &week) && scan_digits(s,… ·1
which scan_count_digits(s)?
  4
    → return scan_digits(s, 2, &mon) && scan_digits(s… ·1
  3
    → return scan_digits(s, 3, &yday) && ordinal_to_d… ·1
  otherwise
    → return 0
```

**Do you know what this does?**

## 5. `gitServiceHandler`

soft-serve · 115 lines

```text
cmd = exec.CommandContext(ctx, "git")
cmd.Dir = scmd.Dir
cmd.Args = append(cmd.Args, []string{ // Enable parti… ·1
if len(scmd.Args) > 0
  → sets cmd.Args  +1
cmd.Args = append(cmd.Args, ".")
cmd.Env = os.Environ()
if len(scmd.Env) > 0
  → cmd.Env = append(cmd.Env, scmd.Env...)  +1
if scmd.CmdFunc != nil → scmd.CmdFunc
if scmd.Stdin != nil
  → maybe return err  +3
if scmd.Stdout != nil
  → maybe return err  +3
if scmd.Stderr != nil
  → maybe return err  +3
cmd.Start()
if err != nil → maybe return err, leaves  +3
wg = &sync.WaitGroup{}
if scmd.Stdin != nil → func  +6
if scmd.Stdout != nil → wg.Add, wg.Done, func  +5
if scmd.Stderr != nil → wg.Add, wg.Done, func  +5
wg.Wait()
err = cmd.Wait()
if err != nil && errors.Is(err, os.ErrNotExi… → return
else if err != nil → maybe return err, leaves  +5
→ return nil
```

**Do you know what this does?**

## 6. `handle_hold_tap`

kanata · 117 lines

```text
if queued.len() as u8 == self.prev_q… self.timeout > 0
  → return None
if let Some(timeout_reset_val) = self.on_press_reset_…
  if let Some(last) = queued.iter().next_back()  +4
self.prev_queue_len = queued.len() as u8
skip_timeout = false
which cfg?
  HoldTapConfig::Default
  HoldTapConfig::HoldOnOtherKeyPress
    for s in queued.iter() → maybe break  +9
  HoldTapConfig::Order { buffer, .. }
    queued = queued.iter()
    while let Some(q) = queued.nex… → maybe break  +14
  HoldTapConfig::PermissiveHold
    queued = queued.iter()
    while let Some(q) = queued.nex… → maybe break  +13
  HoldTapConfig::Custom(func)
    waiting_action, local_skip = …(…) ·2
    if waiting_action.is_some() → return
    skip_timeout = local_skip
  HoldTapConfig::CustomWithReason(func)
    decision, local_skip = func(…) ·2
    if let Some((action, decision_reason)) = decision
      → return self.resolve_tap_hold(acti…  +1
    skip_timeout = local_skip
if let Some(&Queued { since: since_release, .. }) = q…
  if self.timeout >= self.delay.saturating_sub(since_…
    → self.resolve_tap_hold
  else → self.resolve_tap_hold
else if self.timeout == 0 && (!skip_timeout)
  self.resolve_tap_hold(WaitingAction::Timeout, …)
else
  { None }
```

**Do you know what this does?**

## 7. `choose_candidate`

beets · 130 lines

```text
choice_opts = tuple(c.long for c in choices)
choice_actions = {c.short: c for c in choices}
task.selected_match = None
if not candidates
  if source.type == "track" → ui.print_
  else → ui.print_  +1
  sel = ui.input_options(choice_opts)
  if sel in choice_actions → return
bypass_candidates = False
if rec != Recommendation.none
  match = candidates[0]
  bypass_candidates = True
while True:
  require = rec <= Recommendation.low
  if not bypass_candidates → maybe return  +28
  bypass_candidates = False
  show_change(match, source)
  task.selected_match = match
  if rec == Recommendation.strong and … → return match
  default = config["import"]["default_action"].as_choice(…
  if default is None → require = True
  if config["import"]["bell"] → ui.print_("\a")
  sel = ui.input_options(…) · if sel == "a" → return match
  if sel in choice_actions → return
```

**Do you know what this does?**

## 8. `jq_next`

jq · 658 lines · ugly

```text
jv_nomem_handler(jq->nomem_handler, …)
pc = stack_restore(jq)
assert(pc)
backtracking = !jq->initial_execution
jq->initial_execution = 0
assert(jv_get_kind(jq->error) == JV_KIND_NULL)
while (1) → maybe return jv_invalid(), maybe break  +516
```

**Do you know what this does?**

## 9. `parse_zippy_inner`

kanata · 454 lines · ugly

```text
if exprs[0].atom(None).expect("should be… → log::warn!
if exprs.len() < 2 → bail_expr!
if exprs[1].atom(s.vars()) isn't Some(fi… → bail_expr!
config = ZchConfig::default()
idle_reactivate_time_seen = false
key_name_mappings_seen = false
chord_deadline_seen = false
smart_space_seen = false
smart_space_punctuation_seen = false
smart_space_punctuation_val_expr = None
user_cfg_char_to_output = ZchCharMappings::new()
pairs = exprs[2..].as_chunks::<2>()
for pair in pairs.0.iter() → can fail  +107
rem = pairs.1
if !rem.is_empty() → bail_expr!
if let Some(val) = smart_space_punctu… → can fail  +34
file_path = Path::new(…).collect(…) ·2
key = (file_path, user_cfg_char_to_output)
if let Some(chords) = dicts.chords.get(&key)
  → return Ok((chords.clone(), config…  +2
(file_path, user_cfg_char_to_output) = &key
if !dicts.files.contains_key(file_path) → can fail  +6
input_data = &dicts.files[file_path]
res = input_data .li… can fail → later: try_fold  +103 ·4
dicts.chords.insert(key, chords.clone())
Ok((chords, config))
```

**Do you know what this does?**

## 10. `decode`

traccar · 314 lines · ugly

```text
buf = (ByteBuf) msg
if buf.getByte(buf.readerIndex()) == '(' → leaves  +13
delimiter = buf.readUnsignedByte()
type = buf.readUnsignedShort()
attribute = buf.readUnsignedShort()
bodyLength = BitUtil.to(attribute, 10)
if BitUtil.check(attribute, 14)
  → buf.readUnsignedByte
else → null
protocolVersion = BitUtil.check(attribute, 14) ? (int…
id = buf.readSlice(…)
if type == MSG_LOCATION_REPORT_2 || type == MSG_LOCAT…
  → index = buf.readUnsignedByte()  +1
else → index = buf.readUnsignedShort()  +1
uniqueId = decodeId(id)
strippedId = StringUtil.stripLeading('0', uniqueId)
deviceSession: if uniqueId.equals(strippedId)
  → getDeviceSession
else → getDeviceSession
if deviceSession == null → return null
if !deviceSession.contains(DeviceSession.KEY_TIMEZONE)
  → deviceSession.set  +2
if type == MSG_TERMINAL_REGISTER
  → maybe channel.writeAndFlush  +9
else if type == MSG_REPORT_TEXT_MESSAGE → return  +11
else if type == MSG_TEXT_MESSAGE_RESPON… → return  +10
else if type == MSG_HEARTBEAT → maybe return  +14
else if type == MSG_TERMINAL_AUTH |… MSG_TIMEZONE_SYNC
  → sendGeneralResponse
else if type == MSG_TERMINAL_ATTRIBUTES → return  +13
… and 17 rows more
```

**Do you know what this does?**

---

.

.

.

# The answers

**1. `AddCollabByUsernameAndRepo`** — It lets a user, given by name, work in a repository with a certain access level, by adding one row to the table of collaborators.
A user name that isn't valid ends it before anything is written; whether the user exists isn't checked here, only by the database.
*Did the steps tell it?* Holds. The SQL isn't shown, and it's what one wants to see.
[The code](https://github.com/charmbracelet/soft-serve/blob/e87b6c01725c8f5fc3632dfc7e01c1d3f4573840/pkg/store/database/collab.go#L19-L40)

**2. `perform`** — After somebody has signed up, it sends them the welcome mail.
Not to those who were invited (they get it when they accept), and not when the user or the team is gone already.
*Did the steps tell it?* Holds.
[The code](https://github.com/outline/outline/blob/5583d46d23148dcb0113663df40770307f3229dd/server/queues/processors/UserCreatedProcessor.ts#L12-L35)

**3. `singletons`** — For every single track that came from Beatport, it fetches the track's data again and writes it into the library, and into the file if asked.
Tracks without an id, or with one that isn't Beatport's, are only named in the log.
*Did the steps tell it?* Holds.
[The code](https://github.com/beetbox/beets/blob/c7422d1933b294f9d39ebd19ed47cc201473be1d/beetsplug/bpsync.py#L80-L113)

**4. `parse_date`** — It reads the date of an ISO 8601 text, in all the ways it may be written: with dashes or without, by month, by week, or by day of the year.
It gives back whether it was one; the first dash decides for the rest.
*Did the steps tell it?* Holds, but one has to know what `*extended` is.
[The code](https://github.com/jqlang/jq/blob/8e5fe4a2dcb7c6c5b2f13f86684fa05410ae25d8/src/iso8601.c#L192-L231)

**5. `gitServiceHandler`** — It starts `git` for a client that connected, and passes what the client sends to it and what it answers back, until it's done.
A folder that doesn't exist becomes "invalid repository"; an error of git's own is given back with git's words.
*Did the steps tell it?* Nearly. That three things run at the same time is there, but as `wg.Add … func`, and one must know the pattern.
[The code](https://github.com/charmbracelet/soft-serve/blob/e87b6c01725c8f5fc3632dfc7e01c1d3f4573840/pkg/git/service.go#L60-L174)

**6. `handle_hold_tap`** — A key that does one thing when tapped and another when held: with every tick, this decides which of the two it is, or that it's too early to say.
The variants differ in what counts as "held" before the time is up: any other key, another key pressed and released, the order of the releases, or a function of the user's.
*Did the steps tell it?* Half. One sees the variants, and that each may decide; not how.
[The code](https://github.com/jtroo/kanata/blob/d6eec8c747ac4c6d617985e31098e704ae6e6ab4/keyberon/src/layout.rs#L605-L721)

**7. `choose_candidate`** — While music is imported, it shows the user what the album might be and asks which it is.
With a strong match, and nobody wanting to be asked, it takes the first by itself; otherwise it asks until there is an answer.
*Did the steps tell it?* Half. The last ten rows are clear; the one with `+27` hides the asking.
[The code](https://github.com/beetbox/beets/blob/c7422d1933b294f9d39ebd19ed47cc201473be1d/beets/ui/commands/import_/session.py#L402-L531)

**8. `jq_next`** — The heart of jq: it runs the compiled filter, one instruction after the other, until there is a next result, and goes back to the last fork to find another one.
It gives back that result, or "nothing more", or an error.
*Did the steps tell it?* No. Everything is in one loop with 517 steps. Seven rows are all that's left, and they say nothing.
[The code](https://github.com/jqlang/jq/blob/8e5fe4a2dcb7c6c5b2f13f86684fa05410ae25d8/src/execute.c#L367-L1024)

**9. `parse_zippy_inner`** — It reads the settings of "zippy chords" out of the configuration, then the file with the chords, and builds the dictionary of them.
A file that was read before with the same settings isn't read again: the dictionary is kept.
*Did the steps tell it?* Half. The last ten rows tell it, the first ten are only names that begin as `false`.
[The code](https://github.com/jtroo/kanata/blob/d6eec8c747ac4c6d617985e31098e704ae6e6ab4/parser/src/cfg/zippychord.rs#L395-L848)

**10. `decode`** — It takes one message of a GPS tracker (the Chinese standard JT/T 808), finds out whose it is, and turns it into a position or answers it, by the message's type.
A tracker that isn't known gets nothing: the message is dropped.
*Did the steps tell it?* Holds, surprisingly: 314 lines, and one sees that it's a list of message types.
[The code](https://github.com/traccar/traccar/blob/30d4501588d4010da3812b1df7c10bdc815f789a/src/main/java/org/traccar/protocol/Jt808ProtocolDecoder.java#L336-L649)

---

**My own count:** five tell it (1, 2, 3, 4, 10), four half or nearly
(5, 6, 7, 9), one tells nothing (8). A function that is one giant
loop stays unreadable here too, until one opens it. The steps don't
make you understand an ugly function; they show you where to look.

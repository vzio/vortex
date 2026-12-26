# The twelve programs

Each has one bug, made after a real one (the origins are from memory, but for zlib's and curl's). `make` builds one.
The answers are at the end.

- **01-ring**, `./ring jobs.txt`: The last line says `560 (expected 586)`: the sum of the jobs that wait is not what was pushed minus what was popped.
- **02-gzhead**, `./gzhead archives.bin`: It crashes (segmentation fault) on archives.bin. A file with the first archives only is read well.
- **03-clock**, `./clock device.log`: It never ends and prints nothing.
- **04-noproxy**, `./noproxy hosts.txt`: `bank.at.co` is reached directly; it should go through the proxy.
- **05-shellargs**, `./runas requests.txt`: Request 9 (leo: cd) is printed with length 5 and as `cd C:`; its last word is lost.
- **06-weblog**, `./weblog`: access.log has fewer lines than expected, and broken ones. With one worker thread it is right.
- **07-net**, `./net`: It never ends, and prints nothing.
- **08-tree**, `./treediff old.tree new.tree`: src/, src/ui/ and draw/ show the same pair of short hashes, and root/ shows those of tests/. Only the innermost folder's are right.
- **09-jtree**, `./jtree settings.txt`: The printed group server.limits lacks `net = 100` and `files = 64`, which the script adds.
- **10-smallvec**, `./plan plan.txt`: It aborts with `std::length_error: basic_string::_M_create`.
- **11-channels**, `./channels messages.txt`: It crashes (segmentation fault).
- **12-squeeze**, `./squeeze input.dat`: It prints the right total and then crashes (most of the time).

## Answers

- 01: ring: `reserve` calls grow_to(cap, self.len) instead of the old capacity (ring.rs, last line of reserve): unwrap_tail computes `wrapped` from len, so jobs move to wrong slots. After: Rust VecDeque::reserve, CVE-2018-1000657. Fact: line 20 `room 4`: cap 8->16, head 6, len 5 passed instead of 8, so 6 jobs move instead of 3.
- 02: gzhead: EXTRA copies when len (already read) is past extra_max: `extra_max - len` is negative and becomes huge (unsigned). Missing test `len < extra_max`. Fact: the archive with number 6 (counted from 0; also right: "the 7th"), extra_len 14 > extra_max 12, len 13, copy 1, so the size is 4294967295.
- 03: clock: to_date loops for ever when year is a leap year and days == 366 (last day of a leap year): no branch changes days. After the Zune/Freescale RTC bug of 31 Dec 2008. Fact: entry 62 of the log, days counter 10593, year 2008, days 366 for ever.
- 04: noproxy: match_host's tail compare lacks the test that the character before the tail is '.', so `bank.at.co` ends with `t.co`. After curl 7.86 noproxy tailmatch. Fact: token `.t.co` (-> `t.co`, 4), name bank.at.co, tail = "t.co", char before is 'a'.
- 05: shellargs: join(): a lone backslash at the end of a word: from[1] is NUL, not a space, so `from++` lands on the NUL, copies it and goes on past the end of the word into the next. Missing `&& from[1]`. After sudo CVE-2021-3156. Fact: word `C:\`, from[1]==0; a NUL is written after `cd C:`; then `now` is read by running past the end.
- 06: weblog: write_log copies into the buffer and does `used += len` without holding the lock (only flushes lock). After Apache httpd bug 25520. Fact: two workers in the copy loop with the same `used`/`at`.
- 07: net: lock order: net_close holds the socket's lock and takes list_lock (release); net_shutdown holds list_lock and takes the socket's lock. After HawkNL 1.6b3. Fact: main in net_shutdown at lock(&s->lock), client in release at lock(&list_lock) called from net_close.
- 08: tree: abbrev returns one of 2 static buffers; diff keeps `from`/`to` across the recursion, whose calls of abbrev overwrite them. After git's find_unique_abbrev static buffer (ef2ed5013c). Fact: overwritten by the recursive diff of ui (then draw) in abbrev.
- 09: jtree: replace(): when the last item is replaced, group->child->prev still points at the old item, so add() links new items after the detached one. After cJSON's ReplaceItemViaPointer. Fact: from `replace server.limits disk 20`; limits.child(cpu)->prev is the old `disk` (value 10).
- 10: smallvec: push_back takes a reference into the list itself; grow() moves/destroys the old items, then T(item) copies from the destroyed one. After LLVM SmallVector D91744. Fact: line 9 `again` (9th push, size 8 = room 8): item refers to steps[0], destroyed (0xdd bytes: length 0xdddd...).
- 11: channels: channel_lookup tests id > channels_alloc instead of >=: channels[channels_alloc] is read past the end. After OpenSSH CVE-2002-0083. Fact: message `window 9 64`, id 9 == channels_alloc 9.
- 12: squeeze: main deletes the queue (frees lock, sets it NULL) before joining the consumers, which still lock q->lock. After pbzip2 0.9.4. Fact: a consumer in pthread_mutex_lock(q->lock) with q->lock NULL, main past queue_delete (in pthread_join).

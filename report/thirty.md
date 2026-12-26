# The thirty functions

Chosen before any rule for the stories was written. Ordinary (20 to
60 lines) and long (101 to 299) ones were drawn by lot, by language;
the ugly ones I picked, the worst I found of each sort: an
interpreter's loop, a parser, decoders of bytes, a layout's state
machine, callbacks in callbacks. One draw was repeated, since the
parser had taken an `#ifdef` for its name.

Go, Rust and C have no exceptions; TypeScript, Python and Java do.

| # | Kind | Repository | Function | Where | Lines |
|---|---|---|---|---|---|
| 1 | ordinary | soft-serve | `Init` | code.go:78 | 55 |
| 2 | ordinary | soft-serve | `AddCollabByUsernameAndRepo` | collab.go:19 | 22 |
| 3 | ordinary | kanata | `layout` | lib.rs:6 | 24 |
| 4 | ordinary | atuin | `usage_row` | session.rs:877 | 24 |
| 5 | ordinary | outline | `SettingRow` | SettingRow.tsx:117 | 31 |
| 6 | ordinary | outline | `perform` | UserCreatedProcessor.ts:12 | 24 |
| 7 | ordinary | jq | `parse_date` | iso8601.c:192 | 40 |
| 8 | ordinary | beets | `write` | m3u.py:71 | 21 |
| 9 | ordinary | beets | `singletons` | bpsync.py:80 | 34 |
| 10 | ordinary | traccar | `decodeCards` | TzoneProtocolDecoder.java:176 | 34 |
| 11 | long | soft-serve | `gitServiceHandler` | service.go:60 | 115 |
| 12 | long | soft-serve | `Update` | repo.go:150 | 139 |
| 13 | long | kanata | `get_icon_p_impl` | win.rs:204 | 141 |
| 14 | long | kanata | `handle_hold_tap` | layout.rs:605 | 117 |
| 15 | long | outline | `setupWorkingTable` | UpdateDocumentsPopularityScoreTask.ts:174 | 129 |
| 16 | long | outline | `createDecorations` | Diff.ts:181 | 215 |
| 17 | long | jq | `compile` | compile.c:1217 | 154 |
| 18 | long | beets | `get_column_layout` | layout.py:200 | 107 |
| 19 | long | beets | `choose_candidate` | session.py:402 | 130 |
| 20 | long | traccar | `decode` | FlexibleReportProtocolDecoder.java:65 | 103 |
| 21 | ugly | jq | `jq_next` | execute.c:367 | 658 |
| 22 | ugly | jq | `main` | main.c:318 | 454 |
| 23 | ugly | kanata | `do_action` | layout.rs:2061 | 586 |
| 24 | ugly | kanata | `parse_zippy_inner` | zippychord.rs:395 | 454 |
| 25 | ugly | kanata | `handle_keystate_changes` | mod.rs:1512 | 892 |
| 26 | ugly | outline | `perform` | WebsocketsProcessor.ts:46 | 1056 |
| 27 | ugly | outline | `createCollectionsAndDocuments` | ImportsProcessor.ts:488 | 386 |
| 28 | ugly | outline | `plugins` | DragHandle.ts:51 | 394 |
| 29 | ugly | traccar | `decode` | Gt06ProtocolDecoder.java:487 | 1169 |
| 30 | ugly | traccar | `decode` | Jt808ProtocolDecoder.java:336 | 314 |

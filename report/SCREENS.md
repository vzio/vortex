# All the screens

Real, 60 columns, colours gone. jq has no language server here: that is
the state "without one". "Loading" is outline (2,895 files), one second
after opening. With a server and at 80x24, 120x40, 200x50: the images.

## A: the search is the front door

*Loading: outline*

```text
outline  symbols 0/6
 find ▏ type words: names, comments and code are searched
 outline
 A fast, collaborative, knowledge base for your team built
 using React and Node.js. Try out Outline using our hosted
 version at www.getoutline.com .
 This is the source code that runs Outline and all the
 associated services. If you want to use Outline then you
 don't need to run this code, A hosted version of the app
 It is made of
  app/                     components, scenes, edito…  114k
  server/                  models, routes, queues, u…  174k
  shared/                  editor, utils, components…   58k
  plugins/                 webhooks, gitlab, notion,…   30k
  __mocks__/               localStorage.ts, window.j…    26
  vite.config.mts                                       328
  build.js                                              297
  vitest.config.mts                                     137
  i18next-parser.config.js                               60
  lint-staged.config.mjs                                 24
  relativeci.config.js                                    6
app/  114.5k loc
 NOR  codex outline                       index, repository
```

*First screen: jq*

```text
jq
 find ▏ type words: names, comments and code are searched
 jq
 `jq` is a lightweight and flexible command-line JSON
 processor akin to `sed`,`awk`,`grep`, and friends for JSON
 data. It's written in portable C and has zero runtime
 Download the latest releases from the GitHub release page.
 The platform-specific assets are standalone executables,
 not archives. On macOS and Linux, rename the downloaded
 It is made of
  src/             jv_dtoa.c, builtin.c, jv.c, compi…   25k
  docs/            The jq website, manpages and some…   344
  scripts/         gen_utf8_tables.py                    22
  compile-ios.sh   Mac C. compile-ios.sh for JQ.         84
 Other files
  config/
  m4/
  sig/
  ChangeLog
  NEWS.md
  AUTHORS
src/  25.0k loc
 NOR  codex jq                            index, repository
```

*A file*

```text
src/jv_parse.c
 find ▏ type words: names, comments and code are searched
 src/jv_parse.c
 Used by: no server for imports
 Uses: no server for imports
 Packages: no server for imports
  jv_parse.c               itself: Enter opens it in the e…
 In it
  TRY()                    #define TRY(x) do {presul…
  parser_init()            static void parser_init(s…
  parser_reset()           static void parser_reset(…
  parser_free()            static void parser_free(s…
─src/jv_parse.c─────────────────────────────────────────────
 #define TRY(x) do {presult msg__ = (x); if (msg__) return
 static void parser_init(struct jv_parser* p, int flags) {
 static void parser_reset(struct jv_parser* p) {
 static void parser_free(struct jv_parser* p) {
 static pfunc value(struct jv_parser* p, jv val) {
 static void push(struct jv_parser* p, jv v) {
 static pfunc parse_token(struct jv_parser* p, char ch) {
 static pfunc stream_token(struct jv_parser* p, char ch) {
jv_parse.c  src/jv_parse.c  833 loc  9 import sites
 NOR  codex jq                                  index, file
```

*A function*

```text
src/jv_parse.c
 find ▏ type words: names, comments and code are searched
 src/jv_parse.c › jv_parse_sized
 Called by: no server for calls
 Calls: no server for calls
 Used in: no server for references
  jv_parse_sized   itself: Enter opens it in the editor
 It is in
  jv_parse.c       jv_parse, jv_parser_free, jv_pars…   833



─src/jv_parse.c › jv_parse_sized:898────────────────────────
 jv jv_parse_sized(const char* string, int length) {







jv_parse_sized()  src/jv_parse.c > jv_parse_sized
 NOR  codex jq                                  index, file
```

*A search*

```text
jq
 find parse error▏
 Named so  8
  yy_syntax_error_argumen… src/parser.c
  YYerror                  src/parser.c
  yytable_value_is_error   src/parser.c
  YYERROR                  src/parser.c
  yysyntax_error           src/parser.c
  YYerror                  src/parser.h
 Say it  56
─src/parser.c:1830──────────────────────────────────────────
 }
 #endif


 static int
 yy_syntax_error_arguments (const yypcontext_t *yyctx,
                            yysymbol_kind_t yyarg[], int yy
 {
   /* Actual size of YYARG. */
   int yycount = 0;                           55 more: C-d
parser.c  src/parser.c  3668 loc  19 import sites
 NOR  codex jq                            index, repository
```

## B, changed: names, and the thing itself

*Loading: outline*

```text
outline  symbols 0/7
outline                   │ outline
 app/                114k │ A fast, collaborative,
 server/             174k │ knowledge base for your team
 shared/              58k │ built using React and Node.js.
 plugins/             30k │ Try out Outline using our
 __mocks__/            26 │ hosted version at
 vite.config.mts      328 │ www.getoutline.com .
 build.js             297 │
 vitest.config.mts    137 │ This is the source code that
 i18next-parser.co…    60 │ runs Outline and all the
 lint-staged.confi…    24 │ associated services. If you
 relativeci.config…     6 │ want to use Outline then you
 vitest.d.ts            1 │ don't need to run this code, A
 docs/                    │ hosted version of the app is
 patches/                 │ offered at getoutline.com. You
 public/                  │ can also find documentation on
 package.json             │ using Outline in our guide.
 app.json                 │
 AGENTS.md                │ If you'd like to run your own
 LICENSE                  │ copy of Outline th 20 more: C-d
outline  377.8k loc
 NOR  codex outline                       index, repository
```

*First screen: jq*

```text
jq
jq                      │ jq
 src/               25k │ `jq` is a lightweight and
 docs/              344 │ flexible command-line JSON
 scripts/            22 │ processor akin to
 compile-ios.sh      84 │ `sed`,`awk`,`grep`, and friends
 config/                │ for JSON data. It's written in
 m4/                    │ portable C and has zero runtime
 sig/                   │ dependencies, allowing you to
 ChangeLog              │ easily slice, filter, map, and
 NEWS.md                │ transform structured data.
 AUTHORS                │
 configure.ac           │ Download the latest releases from
 Makefile.am            │ the GitHub release page. The
 COPYING                │ platform-specific assets are
 README.md              │ standalone executables, not
 jq.spec                │ archives. On macOS and Linux,
 SECURITY.md            │ rename the downloaded file to
 Dockerfile             │ `jq` and make it executable with
 KEYS                   │ `chmod +x jq`.
 libjq.pc.in            │                      10 more: C-d
jq  44.8k loc
 NOR  codex jq                            index, repository
```

*A folder*

```text
jq
jq                      │ src
 src/               25k │ jv_dtoa.c   The author of this s…
 docs/              344 │ builtin.c
 scripts/            22 │ jv.c        Redistribution and u…
 compile-ios.sh      84 │ compile.c
 config/                │ util.c      This code was contri…
 m4/                    │ execute.c
 sig/                   │ jv_parse.c
 ChangeLog              │ main.c
 NEWS.md                │ jv_aux.c
 AUTHORS                │ linker.c
 configure.ac           │ jv_print.c
 Makefile.am            │ iso8601.c   A self-contained ISO…
 COPYING                │ libm.h
 README.md              │ jv.h
 jq.spec                │ jv_alloc.c
 SECURITY.md            │ lexer.l
 Dockerfile             │ bytecode.c
 KEYS                   │ jv_unicode…
 libjq.pc.in            │ exec_stack…          23 more: C-d
src/  25.0k loc
 NOR  codex jq                            index, repository
```

*A file*

```text
src/jv_parse.c
jv_parse.c                │ src/jv_parse.c
 TRY()                    │ relations    no server for
 parser_init()            │              imports
 parser_reset()           │ changes with shtest
 parser_free()            │
 value()                  │ #define TRY(x) do {presult msg_
 push()                   │ static void parser_init(struct
 parse_token()            │ static void parser_reset(struct
 stream_token()           │ static void parser_free(struct
 tokenadd()               │ static pfunc value(struct jv_pa
 unhex4()                 │ static void push(struct jv_pars
 found_string()           │ static pfunc parse_token(struct
 check_literal()          │ static pfunc stream_token(struc
 classify()               │ static pfunc tokenadd(struct jv
 parse_check_done()       │ static int unhex4(char* hex) {
 stream_check_done…       │ static pfunc found_string(struc
 seq_check_truncat…       │ static pfunc check_literal(stru
 stream_seq_check_…       │ static chclass classify(char c)
 parse_is_top_num()       │ static int parse_check_done(str
 stream_is_top_num…       │ static int stream_check_done(st
jv_parse.c  src/jv_parse.c  833 loc  9 import sites
 NOR  codex jq                                  index, file
```

*A function*

```text
src/jv_parse.c
find jv_parse_sized             │ src/jv_parse.c › jv_pars…
 called so                      │ jv jv_parse_sized(const c
 jv_parse_sized      …v_parse.c │   return jv_parse_sized_c
 jv_parse_sized        src/jv.h │ }
 jv_parse_sized_cus… …v_parse.c │
 says so                        │
 YY_STATE_EOF        …c/lexer.c │
 lexer.l             …c/lexer.l │
 NEWS.md                NEWS.md │
 f_json_parse        …builtin.c │
 jv_parse            …v_parse.c │
 jv_parse_custom_fl… …v_parse.c │
 err_data            …jq_test.c │
                                │
                                │
                                │
                                │
                                │
                                │
                                │             2 places: n N
jv_parse.c  src/jv_parse.c  833 loc  9 import sites
 NOR  codex jq                                  index, file
```

*A search*

```text
jq
find parse error                │ src/parser.c › yy_syntax…
 called so                      │ yy_syntax_error_arguments
 yy_syntax_error_ar… …/parser.c │
 yytable_value_is_e… …/parser.c │ {
 yysyntax_error      …/parser.c │   /* Actual size of YYARG
 YYerror             …/parser.c │   int yycount = 0;
 YYERROR             …/parser.c │   /* There are many possi
 YYerror             …/parser.h │      - If this state is a
 says so                        │        the only way this
 jv_parser           …v_parse.c │        is an error action
 shtest              …ts/shtest │        tokens because the
 main                src/main.c │      - The only way there
 jv_parser           …v_parse.c │        this state is a co
 YYMAXDEPTH          …/parser.c │        detecting the abse
 jv_parser           …v_parse.c │        that there is no u
 jv_parser           …v_parse.c │        case, just report
 week_to_days        …iso8601.c │      - Don't assume there
 jq_util_input_get_… src/util.c │        consistent state w
 f_json_parse        …builtin.c │        previous inconsist
 parser.y            …/parser. 34        action, or user se
parser.c  src/parser.c  3668 loc  19 import sites
 NOR  codex jq                            index, repository
```

*Who uses it, without a server*

```text
src/jv_parse.c
jv_parse_sized is named in      │ src/lexer.c › YY_STATE_E…
 YY_STATE_EOF       src/lexer.c │ YY_RULE_SETUP
 lexer.l            src/lexer.l │ #line 90 "src/lexer.l"
 NEWS.md                NEWS.md │ {
 f_json_parse     src/builtin.c │   yylval->literal = jv_st
 jv_parse        src/jv_parse.c │ }
 err_data         src/jq_test.c │     YY_BREAK
                                │ case 40:
                                │ YY_RULE_SETUP
                                │ #line 94 "src/lexer.l"
                                │ {
                                │    yylval->literal = jv_p
                                │ }
                                │     YY_BREAK
                                │ case 41:
                                │ YY_RULE_SETUP
                                │ #line 98 "src/lexer.l"
                                │ {
                                │   yy_push_state(IN_QQSTRI
                               95   return QQSTRING_START;N
lexer.c  src/lexer.c  2277 loc  10 import sites
 NOR  codex jq                                  index, file
```

## C: a table of contents

*Loading: outline*

```text
outline
   A fast, collaborative, knowledge base for your team
   built using React and Node.js. Try out Outline using
   our hosted version at www.getoutline.com .
   This is the source code that runs Outline and all the
   associated services. If you want to use Outline then…

 ▸ app/                 components, scenes, editor, …  114k
 ▸ server/              models, routes, queues, util…  174k
 ▸ shared/              editor, utils, components, t…   58k
 ▸ plugins/             webhooks, gitlab, notion, gi…   30k
 ▸ __mocks__/           localStorage.ts, window.js, …    26
 ▸ build.js             build, watchSources, getDest…   297
 ▸ vite.config.mts      loadEnvironment: Loads the .…   328
 ▸ vitest.config.mts                                    137
 ▸ i18next-parser.conf… defaultValue                     60
 ▸ lint-staged.config.… oxlint: oxlint exits 1 when …    24
 ▸ relativeci.config.js                                   6
 ▸ vitest.d.ts                                            1
 ▸ 16 other  docs, patches, public, package.json, app.jso…

app/  114.5k loc
 NOR  codex outline                       index, repository
```

*First screen: jq*

```text
jq
   `jq` is a lightweight and flexible command-line JSON
   processor akin to `sed`,`awk`,`grep`, and friends for
   JSON data. It's written in portable C and has zero
   runtime dependencies, allowing you to easily slice,
   filter, map, and transform structured data.…

 ▸ src/             jv_dtoa.c, builtin.c, jv.c, comp…   25k
 ▸ docs/            The jq website, manpages and som…   344
 ▸ scripts/         gen_utf8_tables.py                   22
 ▸ compile-ios.sh   Mac C. compile-ios.sh for JQ.        84
 ▸ 18 other  config, m4, sig, ChangeLog, NEWS.md, AUTHORS…









src/  25.0k loc
 NOR  codex jq                            index, repository
```

*A folder*

```text
src
   `jq` is a lightweight and flexible command-line JSON
   processor akin to `sed`,`awk`,`grep`, and friends for
   JSON data. It's written in portable C and has zero
   runtime dependencies, allowing you to easily slice,
   filter, map, and transform structured data.…

 ▾ src/             jv_dtoa.c, builtin.c, jv.c, comp…   25k
   ▾ jv_dtoa.c          The author of this software …  4.1k
       The author of this software is David M. Gay.
       Permission to use, copy, modify, and distribute
       this software for any purpose without fee is
       hereby granted, provided that this entire notice
       is included in all copies of any software which is
       or includes a copy or modification of this…
     ▸ Bug()                #define Bug(x) {fprintf(…
     ▸ word0()              #define word0(x) (x)->L[…
     ▸ word1()              #define word1(x) (x)->L[…
     ▸ dval()               #define dval(x) (x)->d
     ▸ Storeinc()           #define Storeinc(a,b,c) …
     ▸ rounded_product()    #define rounded_product(…
jv_dtoa.c  src/jv_dtoa.c  4083 loc  11 import sites
 NOR  codex jq                                index, folder
```

*A file*

```text
src/jv_dtoa.c
   processor akin to `sed`,`awk`,`grep`, and friends for
   JSON data. It's written in portable C and has zero
   runtime dependencies, allowing you to easily slice,
   filter, map, and transform structured data.…

 ▾ src/             jv_dtoa.c, builtin.c, jv.c, comp…   25k
   ▾ jv_dtoa.c          The author of this software …  4.1k
       The author of this software is David M. Gay.
       Permission to use, copy, modify, and distribute
       this software for any purpose without fee is
       hereby granted, provided that this entire notice
       is included in all copies of any software which is
       or includes a copy or modification of this…
     ▸ Bug()                #define Bug(x) {fprintf(…
     ▸ word0()              #define word0(x) (x)->L[…
     ▾ word1()              #define word1(x) (x)->L[…
         #define word1(x) (x)->L[0] #else #define
         word0(x) (x)->L[0] #define word1(x) (x)->L[1]
         #endif #define dval(x) (x)->d #ifndef…
         called by, calls: no server for calls
word1()  src/jv_dtoa.c > word1
 NOR  codex jq                                  index, file
```

*A function*

```text
src/jv_dtoa.c
       The author of this software is David M. Gay.
       Permission to use, copy, modify, and distribute
       this software for any purpose without fee is
       hereby granted, provided that this entire notice
       is included in all copies of any software which is
       or includes a copy or modification of this…
     ▸ Bug()                #define Bug(x) {fprintf(…
     ▸ word0()              #define word0(x) (x)->L[…
     ▾ word1()              #define word1(x) (x)->L[…
         #define word1(x) (x)->L[0] #else #define
         word0(x) (x)->L[0] #define word1(x) (x)->L[1]
         #endif #define dval(x) (x)->d #ifndef…
         called by, calls: no server for calls
     ▸ dval()               #define dval(x) (x)->d
     ▸ Storeinc()           #define Storeinc(a,b,c) …
     ▾ rounded_product()    #define rounded_product(…
         #define rounded_product(a,b) a = rnd_prod(a, b)
         #define rounded_quotient(a,b) a = rnd_quot(a, b)
         extern double rnd_prod(double, double),…
         called by, calls: no server for calls
rounded_product()  src/jv_dtoa.c > rounded_product
 NOR  codex jq                                  index, file
```

A folder in A looks like its first screen; C uses today's search (`s`),
which finds names.

## Images

Today: atuin, 120x40

![Today: atuin, 120x40](today-first.png)

Today: jv.c in jq

![Today: jv.c in jq](today-file.png)

A: atuin, 120x40

![A: atuin, 120x40](a-search.png)

B: atuin, 120x40

![B: atuin, 120x40](b-first.png)

B: a search

![B: a search](b-search.png)

B: a function, rust-analyzer there, its calls still coming

![B: a function, rust-analyzer there, its calls still coming](b-func.png)

B: who names it

![B: who names it](b-callers.png)

B at 80x24

![B at 80x24](b-80x24-callers.png)

B at 200x50

![B at 200x50](b-200x50.png)

C: atuin, 120x40

![C: atuin, 120x40](c-first.png)


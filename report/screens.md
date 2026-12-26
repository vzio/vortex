# Screens of the designs

Taken from the running versions, 60 columns wide unless it says otherwise. Nothing is redrawn.

## A: print without printing

**Before anything runs**

```text
    1  /* jtree FILE: runs a script that builds a tree of se
    2   *   add PATH KEY VALUE       puts a value (or `{}`,
    3   *   replace PATH KEY VALUE   puts another in its pla
    4   *   remove PATH KEY
    5   * PATH is `.` or keys separated by dots. */
    6  #include <stdio.h>
    7  #include <stdlib.h>
    8  #include <string.h>
    9
   10  /* The items of a group are a list. The first one's `
   11   * end needs no walk; the last one's `next` is NULL.
   12  struct item {
   13      struct item *next, *prev, *child;
   14      char key[16], value[16];
   15  };
   16
   17  static struct item *new_item(const char *key, const c
   18      struct item *it = calloc(1, sizeof *it);
   19      snprintf(it->key, sizeof it->key, "%s", key);
 NOR   jtree.c                                   1 sel  1:1
 0 lines marked · r runs the program
 p note this line  P this function  x add an expression
 r run  R other arguments  tab notes  esc leave
```

**At a stop**

```text
   55       it->next = NULL;
   56   } else if (first->prev) {
   57       struct item *last = first->prev;   │ first = →5…
▶  58       last->next = it;   │ last->next = NULL   it = →…
   59       it->prev = last;
   60       first->prev = it;
   61   }
 NOR   jtree.c                                  1 sel  58:9
 ▶ last->next = NULL
 ▶ it = →5a4d0 {next NULL, prev NULL, child NULL, key "serve
 ▶ last = →5a490 {next NULL, prev →5a490, child NULL, key "e
 the program ended · ./jtree
 time  where          [last->next]  group
>   1  add:58          NULL          →fb2f0 {next NULL, prev
    2  add:58          ·             →5a490 {next →5a4d0, pr
    3  add:58          ·             ·
    4  add:58          ·             →5a490 {next →5a4d0, pr
    5  add:58          ·             →5a4d0 {next NULL, prev
    6  add:58          ·             ·
    7  add:58          ·             →5a6d0 {next NULL, prev
    8  add:58          ·             ·
 j k row  h l column  n N next change  / filter
 ret whole value  tab code  r run again  esc
```

**A deep structure, opened**

```text
   55       it->next = NULL;
   56   } else if (first->prev) {
   57       struct item *last = first->prev;   │ first = →5…
▶  58       last->next = it;   │ last->next = NULL   it = →…
   59       it->prev = last;
   60       first->prev = it;
   61   }
 NOR   jtree.c                                  1 sel  58:9
 ▶ last->next = NULL
 ▶ it = →5a4d0 {next NULL, prev NULL, child NULL, key "serve
 ▶ last = →5a490 {next NULL, prev →5a490, child NULL, key "e
 it = →5a4d0 {next NULL, prev NULL, child NULL, key "server"
 time  where          [it]                        first
>   1  add:58          →5a4d0 {next NULL, prev N…  →5a490 {n
    2  add:58          →5a550 {next NULL, prev N…  →5a510 {n
    3  add:58          →5a590 {next NULL, prev N…  →5a510 {n
    4  add:58          →5a610 {next NULL, prev N…  →5a5d0 {n
    5  add:58          →5a690 {next NULL, prev N…  →5a650 {n
    6  add:58          →5a6d0 {next NULL, prev N…  →5a650 {n
    7  add:58          →5a750 {next NULL, prev N…  →5a710 {n
    8  add:58          →5a790 {next NULL, prev N…  →5a710 {n
 j k row  h l column  n N next change  / filter
 ret whole value  tab code  r run again  esc
```

**Two threads that wait for each other**

```text
   10
   11  struct sock { int open, group; pthread_mutex_t lock;
   12
   13  static struct sock sockets[MAX_SOCKETS];
   14  static pthread_mutex_t list_lock = PTHREAD_MUTEX_INIT
   15  static int running, open_count, closed_total;
   16
▶  17  static void lock(pthread_mutex_t *m) { pthread_mutex_
   18  static void unlock(pthread_mutex_t *m) { pthread_mute
   19
   20  static int net_open(int group) {
   21      int found = -1;
   22      lock(&list_lock);
 NOR   net.c                                    1 sel  17:1
 ▶ m = →583c0
 the run stopped: paused
 time  where              [m]
    1  T2  release:44
    2  T2  release:44
   end T1  paused, in futex_wait  lock:17 ‹ net_shutdown:67
>  end T2  was here, in futex_wait  lock:17 ‹ release:44 ‹ n
 j k row  h l column  n N next change  / filter
 ret whole value  tab code  r run again  esc
```

**The adapter is missing**

```text
    1  /* net: a small network layer. One thread opens and c
    2   * after a while. It should end with "closed N socket
    3  #include <pthread.h>
    4  #include <stdio.h>
    5  #include <stdlib.h>
    6  #include <string.h>
    7  #include <unistd.h>
    8
    9  #define MAX_SOCKETS 16
   10
   11  struct sock { int open, group; pthread_mutex_t lock;
   12
   13  static struct sock sockets[MAX_SOCKETS];
   14  static pthread_mutex_t list_lock = PTHREAD_MUTEX_INIT
   15  static int running, open_count, closed_total;
   16
   17  static void lock(pthread_mutex_t *m) { pthread_mutex_
 NOR   net.c                                     1 sel  1:1
 couldn't start: lldb-dap: No such file or directory (os err
 time  where
>  end couldn't start: lldb-dap: No such file or directory (
 j k row  h l column  n N next change  / filter
 ret whole value  tab code  r run again  esc
```

**Looking for when it went wrong: every time the line ran, with what was printed**

```text
   33      if (tokenlen == namelen)
   34          return !strncasecmp(token, name, namelen);
   35      if (tokenlen < namelen) {
   36          const char *tail = name + (namelen - tokenlen
◆  37          return !strncasecmp(token, tail, tokenlen);
   38      }
   39      return 0;
   40  }
   41
 NOR   noproxy.c                                1 sel  37:1
 the program ended · ./noproxy  hosts.txt
 time  where          [name]                  namelen    tok
>      prints  localhost                    direct
    1  match_host:37   "wiki.intra.lan"        14         "l
       prints  wiki.intra.lan               direct
       prints  intra.lan                    direct
       prints  www.example.com              proxy
       prints  build.example.com            direct
       prints  eu.build.example.com         direct
 j k row  h l column  n N next change  / filter
 ret whole value  tab code  r run again  esc
```

## B: the stop in the code

**Before anything runs**

```text
    1  /* jtree FILE: runs a script that builds a tree of se
    2   *   add PATH KEY VALUE       puts a value (or `{}`,
    3   *   replace PATH KEY VALUE   puts another in its pla
    4   *   remove PATH KEY
    5   * PATH is `.` or keys separated by dots. */
    6  #include <stdio.h>
    7  #include <stdlib.h>
    8  #include <string.h>
    9
   10  /* The items of a group are a list. The first one's `
   11   * end needs no walk; the last one's `next` is NULL.
   12  struct item {
   13      struct item *next, *prev, *child;
   14      char key[16], value[16];
   15  };
   16
   17  static struct item *new_item(const char *key, const c
   18      struct item *it = calloc(1, sizeof *it);
   19      snprintf(it->key, sizeof it->key, "%s", key);
 NOR   jtree.c                                   1 sel  1:1
 nothing runs · r runs the program
 d breakpoint  r run  R other arguments  p printed
 esc leave
```

**At a stop**

```text
   49
   50  tic void add(struct item *group, struct item *it) {
   51   struct item *first = group->child;
   52   if (!first) {
   53       group->child = it;   │ group = →5a490 {next →5a…
   54       it->prev = it;
   55       it->next = NULL;
   56   } else if (first->prev) {
   57       struct item *last = first->prev;   │ first = →5…
▶  58       last->next = it;   │ last->next = NULL   it = →…
   59       it->prev = last;
   60       first->prev = it;
   61   }
   62
   63
 NOR   jtree.c                                  1 sel  58:9
 ▶ last->next = NULL
 ▶ it = →5a610 {next NULL, prev NULL, child NULL, key "ruler
 ▶ last = →5a590 {next NULL, prev →5a550, child NULL, key "w
 breakpoint · main:114 › run:104 › [add:58]
 . next  i into  o out  c go on  u U caller, back
 ret open value  x expression  t threads  p printed
 d breakpoint  r again  esc
```

**A deep structure, opened**

```text
   55       it->next = NULL;
   56   } else if (first->prev) {
   57       struct item *last = first->prev;   │ first = →5…
▶  58       last->next = it;   │ last->next = NULL   it = →…
   59       it->prev = last;
   60       first->prev = it;
   61   }
   62
 NOR   jtree.c                                  1 sel  58:9
 ▶ last->next = NULL
 ▶ it = →5a610 {next NULL, prev NULL, child NULL, key "ruler
 ▶ last = →5a590 {next NULL, prev →5a550, child NULL, key "w
 breakpoint · main:114 › run:104 › [add:58]
>*first.next->next = {next NULL, prev →5a550, child NULL, ke
   next = NULL
   prev = →5a550 {next →5a590, prev →5a5d0, child NULL, key
     next = →5a590 {next NULL, prev →5a550, child NULL, key
       next = NULL
       prev = →5a550 {next →5a590, prev →5a5d0, child NULL,
         next = →5a590
         prev = →5a5d0
         child = NULL
 j k move  ret open  esc close  ·  . i o c go on
```

**Two threads that wait for each other**

```text
    6  #include <string.h>
    7  #include <unistd.h>
    8
    9  #define MAX_SOCKETS 16
   10
   11  struct sock { int open, group; pthread_mutex_t lock;
   12
   13  static struct sock sockets[MAX_SOCKETS];
   14  static pthread_mutex_t list_lock = PTHREAD_MUTEX_INIT
   15  static int running, open_count, closed_total;
   16
▶  17  static void lock(pthread_mutex_t *m) { pthread_mutex_
   18  static void unlock(pthread_mutex_t *m) { pthread_mute
   19
   20  static int net_open(int group) {
   21      int found = -1;
   22      lock(&list_lock);
 NOR   net.c                                    1 sel  17:1
 ▶ m = →580b8
 paused · main:104 …ock:17] › futex_wait · thread 1 of 2
>1 in futex_wait from lock:17 ‹ net_shutdown:67 ‹ main:104
 2 in futex_wait from lock:17 ‹ release:44 ‹ net_close:56 ‹
 j k move  ret open  esc close  ·  . i o c go on
```

**The adapter is missing**

```text
    1  /* net: a small network layer. One thread opens and c
    2   * after a while. It should end with "closed N socket
    3  #include <pthread.h>
    4  #include <stdio.h>
    5  #include <stdlib.h>
    6  #include <string.h>
    7  #include <unistd.h>
    8
    9  #define MAX_SOCKETS 16
   10
   11  struct sock { int open, group; pthread_mutex_t lock;
   12
   13  static struct sock sockets[MAX_SOCKETS];
   14  static pthread_mutex_t list_lock = PTHREAD_MUTEX_INIT
   15  static int running, open_count, closed_total;
   16
   17  static void lock(pthread_mutex_t *m) { pthread_mutex_
   18  static void unlock(pthread_mutex_t *m) { pthread_mute
   19
 NOR   net.c                                     1 sel  1:1
 couldn't start: lldb-dap: No such file or directory (os err
 d breakpoint  r run  R other arguments  p printed
 esc leave
```

**The main screen at 80x24**

```text
   49
   50  atic void add(struct item *group, struct item *it) {
   51    struct item *first = group->child;
   52    if (!first) {
   53        group->child = it;   │ group = →5a490 {next →5a4d0, prev →5a4d0, c…
   54        it->prev = it;
   55        it->next = NULL;
   56    } else if (first->prev) {
   57        struct item *last = first->prev;   │ first = →5a5d0 {next →5a550, …
▶  58        last->next = it;   │ last->next = NULL   it = →5a610 {next NULL, p…
   59        it->prev = last;
   60        first->prev = it;
   61    }
   62
   63
   64  atic struct item *detach(struct item *group, struct item *it) {
 NOR   jtree.c                                                      1 sel  58:9
 ▶ last->next = NULL
 ▶ it = →5a610 {next NULL, prev NULL, child NULL, key "ruler", value "80"} (was
 ▶ last = →5a590 {next NULL, prev →5a550, child NULL, key "wrap", value "off"} (
 breakpoint · main:114 › run:104 › [add:58]
 . next  i into  o out  c go on  u U caller, back  ret open value  x expression
 t threads  p printed  d breakpoint  r again  esc
```

**Looking for when it went wrong: a breakpoint and steps; B has nothing else**

```text
   71      if (old->hash == new->hash) return 0;
   72      if (!old->child && !new->child) {
   73          indent(new->depth);
   74          printf("~ %s\n", new->name);
   75          opt->files++;
   76          return 1;
   77      }
●  78      const char *from = abbrev(old->hash, opt->width);
   79      const char *to = abbrev(new->hash, opt->width);
▶  80      for (struct node *n = new->child; n; n = n->next)
   81          struct node *o = find(old->child, n->name);
   82          if (o) {
   83              changes += diff(o, n, opt);
   84          } else {
   85              indent(n->depth);
 NOR   treediff.c                               1 sel  80:5
 ▶ new->child = →584a0 {name "src", hash 1645721392849933640
 ▶ new = →58468 {name "root", hash 7982325351148253295, dept
 ▶ n = NULL
 step · main:106 › [diff:80]
 . next  i into  o out  c go on  u U caller, back
 ret open value  x expression  t threads  p printed
 d breakpoint  r again  esc
```

## C: backwards from what is wrong

**Before anything runs**

```text
    1  /* jtree FILE: runs a script that builds a tree of se
    2   *   add PATH KEY VALUE       puts a value (or `{}`,
    3   *   replace PATH KEY VALUE   puts another in its pla
    4   *   remove PATH KEY
    5   * PATH is `.` or keys separated by dots. */
    6  #include <stdio.h>
    7  #include <stdlib.h>
    8  #include <string.h>
    9
   10  /* The items of a group are a list. The first one's `
   11   * end needs no walk; the last one's `next` is NULL.
   12  struct item {
   13      struct item *next, *prev, *child;
   14      char key[16], value[16];
   15  };
   16
   17  static struct item *new_item(const char *key, const c
   18      struct item *it = calloc(1, sizeof *it);
   19      snprintf(it->key, sizeof it->key, "%s", key);
 NOR   jtree.c                                   1 sel  1:1
 nothing ran yet · r runs the program
 r run to its end  a all times of this line
 R other arguments  p printed  esc leave
```

**At a stop**

```text
   84  }
   85
   86  static void print(const struct item *it, int depth) {
   87      for (; it; it = it->next) {
   88          printf("%*s%s", depth * 2, "", it->key);
   89          if (it->child || !it->value[0]) {
   90              puts(":");
   91              print(it->child, depth + 1);   │ depth =…
   92          } else {
▶  93              printf(" = %s\n", it->value);   │ it->va…
   94          }
   95      }
   96  }
   97
   98  static void run(struct item *root, char *line) {
   99      char what[12], path[64], key[16], value[16] = "";
 NOR   jtree.c                                 1 sel  93:13
 ▶ it->value = "20"
 ▶ it = →5a7d0 {next NULL, prev →5a710, child NULL, key "dis
 it prints this · m…:91 › [print:93] › __GI___libc_write
 w who wrote it  a all times of this line  u U caller, back
 ret open value  x expression  o moment before  t threads
 p printed  r from the end  esc
```

**A deep structure, opened**

```text
   89          if (it->child || !it->value[0]) {
   90              puts(":");
   91              print(it->child, depth + 1);   │ depth =…
   92          } else {
▶  93              printf(" = %s\n", it->value);   │ it->va…
   94          }
   95      }
   96  }
   97
 NOR   jtree.c                                 1 sel  93:13
 ▶ it->value = "20"
 ▶ it = →5a7d0 {next NULL, prev →5a710, child NULL, key "dis
 it prints this · m…:91 › [print:93] › __GI___libc_write
>*it.prev = {next →5a7d0, prev →5a850, child NULL, key "cpu"
   next = →5a7d0 {next NULL, prev →5a710, child NULL, key "d
     next = NULL
     prev = →5a710 {next →5a7d0, prev →5a850, child NULL, ke
       next = →5a7d0 {next NULL, prev →5a710, child NULL, ke
         next = NULL
         prev = →5a710
         child = NULL
         key = "disk"
 j k move  ret open  w who wrote it  esc close
```

**Two threads that wait for each other**

```text
    6  #include <string.h>
    7  #include <unistd.h>
    8
    9  #define MAX_SOCKETS 16
   10
   11  struct sock { int open, group; pthread_mutex_t lock;
   12
   13  static struct sock sockets[MAX_SOCKETS];
   14  static pthread_mutex_t list_lock = PTHREAD_MUTEX_INIT
   15  static int running, open_count, closed_total;
   16
▶  17  static void lock(pthread_mutex_t *m) { pthread_mutex_
   18  static void unlock(pthread_mutex_t *m) { pthread_mute
   19
   20  static int net_open(int group) {
   21      int found = -1;
   22      lock(&list_lock);
 NOR   net.c                                    1 sel  17:1
 ▶ m = →580b8
 paused · main:104 …ock:17] › futex_wait · thread 1 of 2
>1 in futex_wait from lock:17 ‹ net_shutdown:67 ‹ main:104
 2 in futex_wait from lock:17 ‹ release:44 ‹ net_close:56 ‹
 j k thread  ret go there  esc close
```

**The adapter is missing**

```text
    1  /* net: a small network layer. One thread opens and c
    2   * after a while. It should end with "closed N socket
    3  #include <pthread.h>
    4  #include <stdio.h>
    5  #include <stdlib.h>
    6  #include <string.h>
    7  #include <unistd.h>
    8
    9  #define MAX_SOCKETS 16
   10
   11  struct sock { int open, group; pthread_mutex_t lock;
   12
   13  static struct sock sockets[MAX_SOCKETS];
   14  static pthread_mutex_t list_lock = PTHREAD_MUTEX_INIT
   15  static int running, open_count, closed_total;
   16
   17  static void lock(pthread_mutex_t *m) { pthread_mutex_
   18  static void unlock(pthread_mutex_t *m) { pthread_mute
   19
   20  static int net_open(int group) {
 NOR   net.c                                     1 sel  1:1
 couldn't start: lldb-dap: No such file or directory (os err
 j k line  ret go to when it printed this  esc close
```

**Looking for when it went wrong: every write of `from[0]`**

```text
   92              indent(o->depth);
   93              printf("- %s\n", o->name);
   94              changes++;
   95          }
   96      indent(new->depth);
▶  97      printf("%s/ %s..%s %d changes\n", new->name, from
   98      opt->folders++;
   99      return changes;
  100  }
  101
  102  int main(int argc, char **argv) {
 NOR   treediff.c                               1 sel  97:5
 ▶ new->name = "src"
 ▶ new = →584a0 {name "src", hash 16457213928499336404, dept
 ▶ changes = 2   from = "612099"   to = "36de05"
 it prints this · m…f:83 › [diff:97] › __GI___libc_write
 time  from[0]: old ⇒ new                 in
    1  ? ⇒ 'f'                            abbrev:50 ‹ diff:7
    2  'f' ⇒ '\0'                         abbrev:50 ‹ diff:7
    3  '\0' ⇒ 'f'                         abbrev:50 ‹ diff:7
    4  'f' ⇒ '\0'                         abbrev:50 ‹ diff:7
    5  '\0' ⇒ '2'                         abbrev:50 ‹ diff:7
    6  '2' ⇒ '\0'                         abbrev:50 ‹ diff:7
>   7  '\0' ⇒ '6'                         abbrev:50 ‹ diff:7
 j k look  ret go to this moment  esc close
```

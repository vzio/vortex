//! Searching in all files of the workspace.

use super::*;

pub(super) fn global_search(cx: &mut Context) {
    #[derive(Debug)]
    struct FileResult<'a> {
        path: Cow<'a, Path>,
        /// 0 indexed line start
        line_start: usize,
        /// 0 indexed line end
        line_end: usize,
    }

    impl FileResult<'_> {
        fn new(path: &Path, line_start: usize, line_end: usize) -> Self {
            Self {
                path: vortex_stdx::path::get_relative_path(path.to_path_buf()),
                line_start,
                line_end,
            }
        }
    }

    struct GlobalSearchConfig {
        smart_case: bool,
        file_picker_config: vortex_view::editor::FilePickerConfig,
        style: PathStyleConfig,
    }

    let config = cx.editor.config();
    let config = GlobalSearchConfig {
        smart_case: config.search.smart_case,
        file_picker_config: config.file_picker.clone(),
        style: PathStyleConfig::new(&cx.editor.theme),
    };

    let columns = [
        PickerColumn::new("path", |item: &FileResult, config: &GlobalSearchConfig| {
            config
                .style
                .stylize(Some(&item.path), Some(item.line_start))
        }),
        PickerColumn::hidden("contents"),
    ];

    let get_files = |query: &str,
                     editor: &mut Editor,
                     config: std::sync::Arc<GlobalSearchConfig>,
                     injector: &ui::picker::Injector<_, _>| {
        if query.is_empty() {
            return async { Ok(()) }.boxed();
        }

        let search_root = vortex_stdx::env::current_working_dir();
        if !search_root.exists() {
            return async { Err(anyhow::anyhow!("Current working directory does not exist")) }
                .boxed();
        }

        let documents: Vec<_> = editor
            .documents()
            .map(|doc| (doc.path().map(ToOwned::to_owned), doc.text().to_owned()))
            .collect();

        let matcher = match RegexMatcherBuilder::new()
            .case_smart(config.smart_case)
            .multi_line(true)
            .build(query)
        {
            Ok(matcher) => {
                // Clear any "Failed to compile regex" errors out of the statusline.
                editor.clear_status();
                matcher
            }
            Err(err) => {
                log::info!("Failed to compile search pattern in global search: {}", err);
                return async { Err(anyhow::anyhow!("Failed to compile regex")) }.boxed();
            }
        };

        let dedup_symlinks = config.file_picker_config.deduplicate_links;
        let injector = injector.clone();
        let search = move || {
            let absolute_root = search_root
                .canonicalize()
                .unwrap_or_else(|_| search_root.clone());
            let searcher = SearcherBuilder::new()
                .binary_detection(BinaryDetection::quit(b'\x00'))
                .multi_line(true)
                .build();
            WalkBuilder::new(search_root)
                .hidden(config.file_picker_config.hidden)
                .parents(config.file_picker_config.parents)
                .ignore(config.file_picker_config.ignore)
                .follow_links(config.file_picker_config.follow_symlinks)
                .git_ignore(config.file_picker_config.git_ignore)
                .git_global(config.file_picker_config.git_global)
                .git_exclude(config.file_picker_config.git_exclude)
                .max_depth(config.file_picker_config.max_depth)
                .filter_entry(move |entry| {
                    filter_picker_entry(entry, &absolute_root, dedup_symlinks)
                })
                .add_custom_ignore_filename(vortex_loader::config_dir().join("ignore"))
                .add_custom_ignore_filename(".vortex/ignore")
                .threads(ui::picker::threads())
                .build_parallel()
                .run(|| {
                    let mut searcher = searcher.clone();
                    let matcher = matcher.clone();
                    let injector = injector.clone();
                    let documents = &documents;
                    Box::new(move |entry: Result<DirEntry, ignore::Error>| -> WalkState {
                        let entry = match entry {
                            Ok(entry) => entry,
                            Err(_) => return WalkState::Continue,
                        };
                        // (a search that finds nothing pushes nothing, which would tell it)
                        if injector.is_shut_down() {
                            return WalkState::Quit;
                        }

                        if !entry.path().is_file() {
                            return WalkState::Continue;
                        }

                        let mut stop = false;
                        let sink = sinks::UTF8(|line_start, line_content| {
                            let line_start = line_start as usize - 1;
                            let line_end = line_start + line_content.lines().count() - 1;
                            stop = injector
                                .push(FileResult::new(entry.path(), line_start, line_end))
                                .is_err();

                            Ok(!stop)
                        });
                        let doc = documents.iter().find(|&(doc_path, _)| {
                            doc_path
                                .as_ref()
                                .is_some_and(|doc_path| doc_path == entry.path())
                        });

                        let result = if let Some((_, doc)) = doc {
                            // there is already a buffer for this file
                            // search the buffer instead of the file because it's faster
                            // and captures new edits without requiring a save
                            if searcher.multi_line_with_matcher(&matcher) {
                                // in this case a continuous buffer is required
                                // convert the rope to a string
                                let text = doc.to_string();
                                searcher.search_slice(&matcher, text.as_bytes(), sink)
                            } else {
                                searcher.search_reader(
                                    &matcher,
                                    RopeReader::new(doc.slice(..)),
                                    sink,
                                )
                            }
                        } else {
                            searcher.search_path(&matcher, entry.path(), sink)
                        };

                        if let Err(err) = result {
                            log::error!("Global search error: {}, {}", entry.path().display(), err);
                        }
                        if stop {
                            WalkState::Quit
                        } else {
                            WalkState::Continue
                        }
                    })
                });
        };
        // the threads of the runtime wait for the keys and the timers: none of them walks
        async move { Ok(tokio::task::spawn_blocking(search).await?) }.boxed()
    };

    let reg = cx.register.unwrap_or('/');
    cx.editor.registers.last_search_register = reg;

    let picker = Picker::new(
        columns,
        1, // contents
        [],
        config,
        move |cx,
              FileResult {
                  path,
                  line_start,
                  line_end,
                  ..
              },
              action| {
            let (line_start, line_end) = (*line_start, *line_end);
            let select = move |editor: &mut Editor, id| {
                let doc = doc_mut!(editor, &id);
                let view = view_mut!(editor);
                let text = doc.text();
                if line_start >= text.len_lines() {
                    editor.set_error(
                    "The line you jumped to does not exist anymore because the file has changed.",
                );
                    return;
                }
                let start = text.line_to_char(line_start);
                let end = text.line_to_char((line_end + 1).min(text.len_lines()));

                doc.set_selection(view.id, Selection::single(start, end));
                if action.align_view(view, doc.id()) {
                    align_view(doc, view, Align::Center);
                }
            };
            if let Err(e) = crate::opening::open(cx.editor, path, action, select) {
                cx.editor
                    .set_error(format!("Failed to open file '{}': {}", path.display(), e));
            }
        },
    )
    .with_preview(
        |_editor,
         FileResult {
             path,
             line_start,
             line_end,
             ..
         }| { Some((path.as_ref().into(), Some((*line_start, *line_end)))) },
    )
    .with_history_register(Some(reg))
    .with_dynamic_query(get_files, Some(275));

    cx.push_layer(Box::new(overlaid(picker)));
}

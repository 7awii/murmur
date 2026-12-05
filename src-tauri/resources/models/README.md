<!--
SOURCE OF TRUTH KEYWORDS: bundled_models_dir, resources_glob, ship_a_model,
  clean_checkout_builds
WHAT:  The folder whose contents are copied into Murmur.app/Contents/Resources.
WHY:   tauri.conf.json bundles `resources/models/*`, and tauri-build fails the
       whole compile when a resource glob matches nothing. The glob used to be
       `*.bin`, and the weights are never committed, so every fresh clone and
       every CI run failed before compiling a line. This README is tracked so
       the glob always matches; it ships in the bundle and nothing reads it.
WHERE: Read by config/paths.rs AppPaths::bundled_models_dir at runtime.
-->

# Bundled models

Drop `ggml-<model-id>.bin` files here to ship them inside the app, for example
`ggml-large-v3-turbo-q5_0.bin` or `ggml-small-q5_1.bin` from
https://huggingface.co/ggerganov/whisper.cpp. They are gitignored.

Leave the folder empty and the app downloads its model on first run instead.
Both builds work.

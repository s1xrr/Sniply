# Translating Sniply

Each UTF-8 file under [locales](locales) contains one language. The app and installer share these catalogs. Keys beginning with `setup_` are only embedded in the installer. There is no separate runtime language pack.

1. Copy [locales/en.txt](locales/en.txt) to a file named after the two- or three-letter lowercase language code, for example `locales/fi.txt`. A regional variant can add an uppercase region code, as in `locales/pt-BR.txt`.
2. Set `native_name` to the language name as its speakers write it, for example `Suomi`. Translate the text after the first equals sign on each line. Keep the keys unchanged. Use one line per entry. Blank lines and lines beginning with `#` are ignored.
3. Keep each `{value}` placeholder. It represents a shortcut, color or error code. It can move within the sentence. Keep shortcut names consistent with the physical keys.
4. Build and test with `cargo test --locked --release`. The build checks for missing, unknown, duplicated or empty entries and placeholder count mismatches. The language menu discovers catalogs at build time.
5. Check the toolbar, settings, pin button, hotkey hints, countdown and notifications. Use short phrases that fit compact controls. To render sample screenshots, set `TEMP` to an empty test directory in a separate shell session and run `cargo test --locked --release preview -- --ignored`. This writes test PNGs into that directory.

English is the fallback for unsupported Windows UI languages. Sniply uses Inter for Latin and Cyrillic and Windows fonts for other scripts. Review `src/i18n.rs` if multiple catalogs share a language code. Check font fallback and layout before contributing other scripts.

For a new UI string, add a snake_case key to each catalog and use `tr!(key)` or `tr!(key, value)` in Rust. Run formatting and Clippy before submitting.

## Как добавить перевод

Скопируй `locales/en.txt` в файл с кодом языка, например `locales/fi.txt`. Строки с префиксом `setup_` нужны установщику. Укажи в `native_name` название языка на нём самом. Переводи только правую часть строк. Сохрани ключи, обозначения клавиш и подстановки `{value}`. После сборки язык появится в меню автоматически. Проверь длину надписей в настройках, панели выделения и уведомлениях.

# Кадр для iPhone

Нативная медиатека на Rust с интерфейсом egui и системным плеером AVPlayer. Вкладки «Медиатека», «Избранное» и «История» загружают данные с домашнего сервера Кадр. Небольшой адаптер на Objective-C открывает системный ввод и AVPlayerViewController.

## Подключение

1. Запустите Java-сервер Кадр в режиме LAN. Подключите iPhone к той же доверенной сети Wi-Fi.
2. Разрешите приложению доступ к локальной сети. В разделе «Сервер» вставьте адрес LAN полностью, вместе с ключом. Не публикуйте этот адрес. Трафик медиатеки идёт по HTTP.
3. Выберите карточку либо нажмите «Ссылка» и вставьте прямой URL видео или HLS. Для локальных файлов рекомендуется MP4 с H.264 и AAC. Кодеки должны поддерживаться AVPlayer.

## Сборка

GitHub Actions собирает Rust для aarch64-apple-ios и запускает Xcode для реального iPhone. Артефакт Kadr-unsigned содержит неподписанный IPA. Для установки нужна подпись Apple.

Для ручной сборки на Mac с Xcode и rustup выполните из корня репозитория

```sh
rustup target add aarch64-apple-ios
cargo build --manifest-path client/Cargo.toml --locked --release --lib --target aarch64-apple-ios
cp client/target/aarch64-apple-ios/release/libkadr.a ios/
open ios/Kadr.xcodeproj
```

Выберите команду разработчика в Signing & Capabilities, задайте свой уникальный Bundle Identifier и запустите на подключённом iPhone. Целевая платформа проекта — физический iPhone с iOS 15 или новее.

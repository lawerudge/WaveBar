WaveBar player icons

The Yandex Music icon uses the official dark-background artwork from
https://yandex.ru/support/music/ru/content-requirements/visual
https://yastatic.net/s3/doc-binary/src/mediaservices/yandex_music_icon_main.png

The Spotify icon identifies the active player and links back to it.
Official artwork: Spotify_Primary_Logo_RGB_Green.png, #1ED760.
https://developer.spotify.com/images/guidelines/design/2024-spotify-logo-icon.zip
https://developer.spotify.com/personal/documentation/design
Original PNG SHA-256: 193ef6f3d236da9a1e1e2991bf44a75a082fb3c99255c9eec9b47ea5f66413f1
Spotify and the Spotify logo are trademarks of Spotify AB.
The player marks remain owned by their respective holders.
The marks are not covered by the license for the WaveBar source code.

The renderer uses straight-alpha BGRA resources (256 x 256 for Spotify,
64 x 64 for Yandex Music). The original Spotify artwork was resampled
uniformly with area filtering and centered on a transparent square.

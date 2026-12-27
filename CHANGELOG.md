# Changelog

## WaveBar 1.0

### Changes in the current portable package

- **Start with Windows.** The switch updates the current user's startup entry immediately, without waiting for Apply. WaveBar asks before replacing another copy's entry and does not override a disable decision made in Windows.
- **Browser setup.** The guide and its companion tab stay paired whether the guide or the helper tab opens first. If WaveBar cannot identify its tabs or the user moves away, it leaves the current tab alone.
- **Firefox.** The WaveBar Music extension reports version 1.0 in Firefox. Chromium keeps its existing internal extension version. The uninstaller recognizes the updated Firefox manifest as well as known older ones.
- **Updates.** WaveBar checks its official GitHub release page in the background when it starts. Click the version card above Feedback to check again or to open a newer stable release. Updates are never downloaded or installed automatically.
- **Profile list.** Adjacent divider lines no longer protrude past the rounded highlight of a selected or hovered profile.
- **Fonts and presets.** Imported WaveBar fonts and personal presets share the same remove button. Its × turns slightly red only when the pointer is directly over it. Keyboard focus keeps its regular color. Built-in items do not show a remove button. Removing an imported font asks for confirmation and leaves its original file untouched.
- **Dropdown lists.** Font and profile lists use a narrower scrollbar gutter and less padding at the ends of the track.

### Earlier changes in 1.0

- Show timed lyrics on a horizontal Windows taskbar. Follow by line or highlight words when timing information is available.
- Read a translation alongside the original. Download local models on demand or import an LRC or SRT file.
- Open the playback card on hover to control compatible desktop players and connected browser tabs.
- Set up profiles, cover colours and fonts. Configure the widget and player card separately.
- Share the visual widget with OBS through a local Browser source.
- Run the app from an extracted portable ZIP. The separate removal tool keeps shared personal data and downloaded models by default.

See the [portable guide](docs/installation.md) and [privacy details](docs/privacy.md).

#### Previous update check

- Opening settings checks the latest public stable release in lawerudge/WaveBar. A new sidebar notice opens its version-specific GitHub page. Manual checks remain available in Application.

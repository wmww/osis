# Android
> Summary: The experimental Android build (app/android): why the UI runs in a View of our own on the UI thread, what the shell must mind, how to build it without Gradle, what works and what was never tried.

## Shape
Android's text input works only through a View's Java `InputConnection`, called on the UI thread. So the whole UI runs on that thread behind a View of ours, and the input connection edits the focused text directly: no copy of the text, no second thread.
- NativeActivity has no input connection. GameActivity mirrors the text on another thread and needs Gradle.

`java/` is an activity, the view and the input connection, all forwarding to native methods. `src/` is the shell over kit's `Start` (notes/app.md, Startup). Gestures, the keyboard rule and the menu's contents are kit's (notes/app.md, Platforms and input).

What to mind:
- **Effects on the view run after the shell is released** (`with_shell`): `restartInput` calls back in at once.
- **Android may make a new view before destroying the old one.** `nativeCreate` closes any shell there is, so the store is never found in use.
- **Reading the clipboard shows a notice.** Ask whether it has text by its description.
- **Back** comes through `OnBackInvokedCallback`: apps targeting 36 get no `onBackPressed`.
- **The store and its keys** are kept out of backups and of `run-as` by the manifest. Set `android:debuggable` locally to look at a store.
- **Logs** stay at info: the dependencies' debug logs were never checked for secrets.
- **The one unsafe block** makes a native window of the Surface. `tools/policy.py` allows exactly one.

## Keyboard
- `ime::Sync` decides what the keyboard is told: every change of selection or composing region, and a restart when the text changed by anything but the keyboard.
- System bars, cutout and keyboard pad the screen (`Started::set_insets`). Before Android 11 the insets are zero and the window is resized.
- The emulator's keyboard commits letter by letter, so composing text has only been tried in kit's own tests, never with a real composing keyboard.

## Build recipe
- Once, no root: the command-line tools, then `sdkmanager "platform-tools" "build-tools;36.0.0" "platforms;android-36" "ndk;27.2.12479018"`, a JDK (Ubuntu's JRE has all it takes), and `rustup target add aarch64-linux-android x86_64-linux-android`. For an emulator also `emulator` and a system image.
- `ANDROID_HOME=<sdk> ANDROID_NDK_ROOT=<sdk>/ndk/<v> app/android/build.sh [arm64|x86_64]` prints the APK's path.
- `app/android/with-ndk <target> CMD...` runs a command with the NDK's linker. The gate lints through it.
- `adb install -r <apk>`, then `adb shell am start -n net.osis.app/.OsisActivity`. Logs: `adb logcat --pid=$(adb shell pidof net.osis.app)`.
- The emulator needs `/dev/kvm` and, as its software GPUs fail (Status), the host's GPU: its user may open that and `/dev/dri/renderD*`. `emulator -accel-check` says whether the first holds.
- Always a release build: a debug one turns on wgpu's labels, which crash the emulator's software Vulkan.

## Status
- Works on the emulator with the host's GPU: drawing, typing, gestures, the selection menu, going to the background and back.
- The emulator's software GPUs lose the device on the first frame. Vello needs compute shaders, and a fallback without a GPU is unbuilt.
- Never tried: a real phone, sync over QUIC, joining, rotation, switching dark mode.
- Missing: other apps' actions in the selection menu (issues/text-input-gaps.md); `requestCursorUpdates`, which floating candidate windows and handwriting use.

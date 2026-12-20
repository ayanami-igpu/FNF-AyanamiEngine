# iOS build

The crate builds as a static library (`libayanami_app.a`) that exposes one C
function, `ayanami_ios_main(assets_dir, data_dir)`. A minimal Xcode project
around it takes a few minutes. **This path was written without access to a Mac
and has not been built or run.**

## 1. Build the library

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
cargo build -p ayanami-app --lib --release --target aarch64-apple-ios      # device
cargo build -p ayanami-app --lib --release --target aarch64-apple-ios-sim  # simulator (Apple silicon)
```

The libraries are in `target/<triple>/release/libayanami_app.a`.

## 2. Create the Xcode project

1. *File > New > Project > iOS > App* (Objective-C, no storyboard needed).
2. Delete the generated `AppDelegate`, `SceneDelegate` and `ViewController`
   files; remove `UIMainStoryboardFile` and the scene manifest from `Info.plist`.
3. Replace `main.m` with:

   ```objc
   #import <UIKit/UIKit.h>

   extern void ayanami_ios_main(const char *assets_dir, const char *data_dir);

   int main(int argc, char *argv[]) {
       @autoreleasepool {
           NSString *assets = [[[NSBundle mainBundle] resourcePath] stringByAppendingPathComponent:@"assets"];
           NSString *docs = NSSearchPathForDirectoriesInDomains(NSDocumentDirectory, NSUserDomainMask, YES).firstObject;
           ayanami_ios_main(assets.UTF8String, docs.UTF8String);
       }
       return 0;
   }
   ```

4. *Build Phases > Link Binary With Libraries*: add `libayanami_app.a` and the
   system frameworks `Metal`, `QuartzCore`, `UIKit`, `AudioToolbox`,
   `CoreAudio`, `AVFoundation`, `CoreGraphics`, `Foundation`, plus `libc++`.
5. *Build Settings > Library Search Paths*: point to the folder with the `.a`.
6. In `Info.plist` set `UIRequiresFullScreen` = YES, `UIStatusBarHidden` = YES
   and limit `UISupportedInterfaceOrientations` to the two landscape values.
7. Prepare the assets and add them as a **folder reference** (blue folder)
   named `assets`:

   ```sh
   tools/prepare-assets.sh /path/to/FNF-AyanamiEngine/assets ios/assets
   ```

`winit` owns the main loop on iOS, so `ayanami_ios_main` never returns while
the app runs.

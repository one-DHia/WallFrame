#import <ScreenSaver/ScreenSaver.h>
#import <AVFoundation/AVFoundation.h>
#import <AppKit/AppKit.h>

@interface WallFrameSaverView : ScreenSaverView
@property (nonatomic, strong) AVQueuePlayer *player;
@property (nonatomic, strong) AVPlayerLooper *looper;
@property (nonatomic, strong) AVPlayerLayer *playerLayer;
@property (nonatomic, strong) CALayer *imageLayer;
@property (nonatomic, copy) NSString *loadedPath;
@end

@implementation WallFrameSaverView

- (instancetype)initWithFrame:(NSRect)frame isPreview:(BOOL)isPreview {
    self = [super initWithFrame:frame isPreview:isPreview];
    if (self) {
        self.wantsLayer = YES;
        self.layer.backgroundColor = [[NSColor blackColor] CGColor];
        self.animationTimeInterval = 1.0 / 30.0;
        [self loadConfiguredWallpaper];
    }
    return self;
}

- (NSDictionary *)readBundledConfig {
    NSBundle *bundle = [NSBundle bundleForClass:[self class]];
    NSURL *cfgURL = [bundle URLForResource:@"config" withExtension:@"json"];
    if (!cfgURL) return nil;
    NSData *data = [NSData dataWithContentsOfURL:cfgURL];
    if (!data) return nil;
    id obj = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
    return [obj isKindOfClass:[NSDictionary class]] ? (NSDictionary *)obj : nil;
}

- (NSString *)resolveMediaPathWithFit:(NSString **)outFit {
    NSBundle *bundle = [NSBundle bundleForClass:[self class]];
    NSDictionary *cfg = [self readBundledConfig];
    NSString *fit = [cfg[@"objectFit"] isKindOfClass:[NSString class]] ? cfg[@"objectFit"] : @"cover";
    if (outFit) *outFit = fit;

    NSString *resDir = [bundle resourcePath];
    if (resDir && [cfg[@"file"] isKindOfClass:[NSString class]]) {
        NSString *candidate = [resDir stringByAppendingPathComponent:cfg[@"file"]];
        if ([[NSFileManager defaultManager] fileExistsAtPath:candidate]) {
            return candidate;
        }
    }

    // Fallback: scan bundle Resources for any wallpaper.* file.
    if (resDir) {
        NSArray<NSString *> *items = [[NSFileManager defaultManager] contentsOfDirectoryAtPath:resDir error:nil];
        for (NSString *name in items) {
            if ([name hasPrefix:@"wallpaper."]) {
                return [resDir stringByAppendingPathComponent:name];
            }
        }
    }
    return nil;
}

- (void)clearMedia {
    if (self.player) {
        [self.player pause];
        self.player = nil;
    }
    self.looper = nil;
    if (self.playerLayer) {
        [self.playerLayer removeFromSuperlayer];
        self.playerLayer = nil;
    }
    if (self.imageLayer) {
        [self.imageLayer removeFromSuperlayer];
        self.imageLayer = nil;
    }
    self.loadedPath = nil;
}

- (void)loadConfiguredWallpaper {
    NSString *fit = @"cover";
    NSString *activePath = [self resolveMediaPathWithFit:&fit];
    if (!activePath || ![[NSFileManager defaultManager] fileExistsAtPath:activePath]) {
        return;
    }
    if ([self.loadedPath isEqualToString:activePath]) {
        return;
    }

    [self clearMedia];
    self.loadedPath = activePath;

    NSString *ext = activePath.pathExtension.lowercaseString;
    NSSet *videoExts = [NSSet setWithArray:@[@"mp4", @"m4v", @"mov", @"webm", @"mkv"]];
    NSSet *imageExts = [NSSet setWithArray:@[@"png", @"jpg", @"jpeg", @"webp", @"bmp", @"gif"]];

    if ([videoExts containsObject:ext]) {
        NSURL *url = [NSURL fileURLWithPath:activePath];
        AVURLAsset *asset = [AVURLAsset URLAssetWithURL:url options:nil];
        AVPlayerItem *item = [AVPlayerItem playerItemWithAsset:asset];
        self.player = [[AVQueuePlayer alloc] init];
        self.player.muted = YES;
        self.looper = [AVPlayerLooper playerLooperWithPlayer:self.player templateItem:item];

        self.playerLayer = [AVPlayerLayer playerLayerWithPlayer:self.player];
        self.playerLayer.frame = self.bounds;
        self.playerLayer.autoresizingMask = kCALayerWidthSizable | kCALayerHeightSizable;
        if ([fit isEqualToString:@"contain"]) {
            self.playerLayer.videoGravity = AVLayerVideoGravityResizeAspect;
        } else if ([fit isEqualToString:@"fill"]) {
            self.playerLayer.videoGravity = AVLayerVideoGravityResize;
        } else {
            self.playerLayer.videoGravity = AVLayerVideoGravityResizeAspectFill;
        }
        [self.layer addSublayer:self.playerLayer];
        [self.player play];
        return;
    }

    if ([imageExts containsObject:ext]) {
        NSImage *img = [[NSImage alloc] initWithContentsOfFile:activePath];
        if (img) {
            self.imageLayer = [CALayer layer];
            self.imageLayer.frame = self.bounds;
            self.imageLayer.autoresizingMask = kCALayerWidthSizable | kCALayerHeightSizable;
            self.imageLayer.contents = img;
            if ([fit isEqualToString:@"contain"]) {
                self.imageLayer.contentsGravity = kCAGravityResizeAspect;
            } else if ([fit isEqualToString:@"fill"]) {
                self.imageLayer.contentsGravity = kCAGravityResize;
            } else {
                self.imageLayer.contentsGravity = kCAGravityResizeAspectFill;
            }
            [self.layer addSublayer:self.imageLayer];
        }
    }
}

- (void)layout {
    [super layout];
    if (self.playerLayer) self.playerLayer.frame = self.bounds;
    if (self.imageLayer) self.imageLayer.frame = self.bounds;
}

- (void)startAnimation {
    [super startAnimation];
    [self loadConfiguredWallpaper];
    if (self.player) [self.player play];
}

- (void)stopAnimation {
    if (self.player) [self.player pause];
    [super stopAnimation];
}

- (void)drawRect:(NSRect)rect {
    [[NSColor blackColor] setFill];
    NSRectFill(rect);
}

- (void)animateOneFrame {
    // AVFoundation drives video frames natively at display refresh rate.
}

- (BOOL)hasConfigureSheet {
    return NO;
}

- (NSWindow *)configureSheet {
    return nil;
}

@end

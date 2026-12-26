// The iPhone/iPad app around the engine: window, OpenGL ES drawable, start screen, controllers,
// vibration, sound session and the check for the game's files.
//
// UIKit owns the main thread. The game runs on a thread of its own (hm_start), which is also the
// only thread that uses OpenGL. Input goes to the game as the state of one XInput pad (hm_set_pad).
#import <AVFAudio/AVFAudio.h>
#import <CoreHaptics/CoreHaptics.h>
#import <GameController/GameController.h>
#import <OpenGLES/EAGL.h>
#import <OpenGLES/ES3/gl.h>
#import <OpenGLES/ES3/glext.h>
#import <QuartzCore/QuartzCore.h>
#import <UIKit/UIKit.h>

#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <pthread.h>
#include <string>
#include <unistd.h>

#include "start_menu.h"

// The engine (gm8emulator/src/ios_main.rs and pad.rs).
extern "C" {
int32_t hm_start(const char* exe);
void hm_pause(bool paused);
void hm_audio_restart(void);
void hm_resize(uint32_t width, uint32_t height);
void hm_set_pad(bool connected, uint16_t buttons, uint8_t lt, uint8_t rt, int16_t lx, int16_t ly, int16_t rx, int16_t ry);
void hm_get_rumble(uint16_t* left, uint16_t* right);
}

// XInput button bits, as the game's getid.gml has them.
enum : uint16_t {
    kUp = 0x0001, kDown = 0x0002, kLeft = 0x0004, kRight = 0x0008,
    kStart = 0x0010, kBack = 0x0020, kLeftStick = 0x0040, kRightStick = 0x0080,
    kLB = 0x0100, kRB = 0x0200, kA = 0x1000, kB = 0x2000, kX = 0x4000, kY = 0x8000,
};

static NSString* const kVibrationKey = @"vibration";
static NSString* const kSkipIntroKey = @"skipIntro";     // the two logos before the game's menu

static NSString* Documents() {
    return NSSearchPathForDirectoriesInDomains(NSDocumentDirectory, NSUserDomainMask, YES).firstObject;
}

static NSString* LogPath() {
    return [Documents() stringByAppendingPathComponent:@"hm-player.log"];
}

#pragma mark - OpenGL ES, on the game's thread

static CAEAGLLayer* g_layer;               // set on the main thread before the game starts
static std::atomic<bool> g_layer_resized{false};
static EAGLContext* g_context;
static GLuint g_framebuffer, g_renderbuffer;

// (Re)allocates the drawable at the layer's size, keeping the engine's framebuffer bindings.
static bool AllocateDrawable() {
    GLint draw = 0, read = 0;
    glGetIntegerv(GL_DRAW_FRAMEBUFFER_BINDING, &draw);
    glGetIntegerv(GL_READ_FRAMEBUFFER_BINDING, &read);
    glBindFramebuffer(GL_FRAMEBUFFER, g_framebuffer);
    glBindRenderbuffer(GL_RENDERBUFFER, g_renderbuffer);
    const BOOL stored = [g_context renderbufferStorage:GL_RENDERBUFFER fromDrawable:g_layer];
    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, g_renderbuffer);
    const GLenum status = glCheckFramebufferStatus(GL_FRAMEBUFFER);
    glBindFramebuffer(GL_DRAW_FRAMEBUFFER, (GLuint)draw);
    glBindFramebuffer(GL_READ_FRAMEBUFFER, (GLuint)read);
    if (!stored || status != GL_FRAMEBUFFER_COMPLETE) {
        fprintf(stderr, "[gl] drawable failed: stored %d, status 0x%04X\n", stored, status);
        return false;
    }
    return true;
}

extern "C" bool hm_shell_gl_create(void) {
    @autoreleasepool {
        g_context = [[EAGLContext alloc] initWithAPI:kEAGLRenderingAPIOpenGLES3];
        if (!g_context || ![EAGLContext setCurrentContext:g_context]) return false;
        g_layer_resized = false;
        glGenFramebuffers(1, &g_framebuffer);
        glGenRenderbuffers(1, &g_renderbuffer);
        return AllocateDrawable();
    }
}

extern "C" uint32_t hm_shell_gl_framebuffer(void) { return g_framebuffer; }

extern "C" void hm_shell_gl_present(void) {
    @autoreleasepool {
        glBindRenderbuffer(GL_RENDERBUFFER, g_renderbuffer);
        [g_context presentRenderbuffer:GL_RENDERBUFFER];
        if (g_layer_resized.exchange(false)) AllocateDrawable();
    }
}

extern "C" void hm_shell_gl_finish(void) {
    if (g_context) glFinish();
}

@interface GameView : UIView
@end
@implementation GameView
+ (Class)layerClass { return CAEAGLLayer.class; }
@end

#pragma mark - Input

static int16_t Axis(double v) { return (int16_t)std::lround(std::clamp(v, -1.0, 1.0) * 32767.0); }

// The controller in use: the one touched last, or any other that is connected.
static __weak GCController* g_gone;        // just disconnected, though iOS may still list it

static GCController* CurrentController() {
    GCController* current = GCController.current;
    if (current.extendedGamepad && current != g_gone && [GCController.controllers containsObject:current]) return current;
    for (GCController* c in GCController.controllers)
        if (c.extendedGamepad && c != g_gone) return c;
    return nil;
}

// What the game gets of a trigger: its travel above its rest. The rest is the lowest value it had since this controller
// came: some report half way, or a held trigger, until they are first moved, and the game would see it held all the
// time. An ordinary trigger has been at 0 from the start, and nothing changes.
static uint8_t FromRest(float value, float& rest, bool fresh) {
    value = std::clamp(value, 0.0f, 1.0f);
    if (fresh || value < rest) rest = value;
    return rest >= 1 ? 0 : (uint8_t)std::lround((value - rest) / (1 - rest) * 255);
}

// The controller as it is and as the game gets it: when a button or trigger changes, and now and then.
static void LogPad(GCExtendedGamepad* g, uint16_t buttons, uint8_t lt, uint8_t rt, uint32_t serial) {
    static uint32_t before = ~0u;
    static CFTimeInterval next = 0;
    static int lines = 0, timed = 0;
    const uint32_t now = (uint32_t)buttons << 4 | (g.leftTrigger.value > 0.2f) | (g.rightTrigger.value > 0.2f) << 1 |
                         (lt > 50) << 2 | (rt > 50) << 3;
    const bool due = CACurrentMediaTime() >= next && timed < 60;
    if (!(now != before && lines < 400) && !due) return;
    if (now != before) lines++; else timed++;
    before = now;
    next = CACurrentMediaTime() + 10;
    fprintf(stderr, "[pad] %u: left %.2f %.2f, right %.2f %.2f, triggers %.3f %.3f, to the game %d %d, buttons %04x\n", serial,
            g.leftThumbstick.xAxis.value, g.leftThumbstick.yAxis.value, g.rightThumbstick.xAxis.value,
            g.rightThumbstick.yAxis.value, g.leftTrigger.value, g.rightTrigger.value, lt, rt, buttons);
}

// What the start screen reads, and the d-pad for the game: the d-pad's buttons and its axes, the left stick, A and
// the menu buttons.
static start_menu::Raw ReadRaw(GCExtendedGamepad* g) {
    start_menu::Raw r;
    if (!g) return r;
    GCControllerDirectionPad* d = g.dpad;
    r.up = d.up.isPressed, r.down = d.down.isPressed, r.left = d.left.isPressed, r.right = d.right.isPressed;
    r.dpad_x = d.xAxis.value, r.dpad_y = d.yAxis.value;
    r.stick_x = g.leftThumbstick.xAxis.value, r.stick_y = g.leftThumbstick.yAxis.value;
    r.a = g.buttonA.isPressed, r.start = g.buttonMenu.isPressed, r.back = g.buttonOptions.isPressed;
    return r;
}

// How often iOS said that something on the controller changed. Only counted, for the log: nothing depends on it.
static int g_change_calls = 0;

// Writes every change of the d-pad as read, with what iOS reported meanwhile: a direction that is pressed and shows
// no line here never reached the app.
static void LogDpad(const start_menu::Raw& r, const char* where) {
    static start_menu::Raw last;
    static int calls = 0;
    const auto step = [](float v) { return std::lround(v * 4); };   // a quarter of the way is a change
    if (r.up == last.up && r.down == last.down && r.left == last.left && r.right == last.right &&
        step(r.dpad_x) == step(last.dpad_x) && step(r.dpad_y) == step(last.dpad_y)) return;
    last = r;
    fprintf(stderr, "[dpad] %s: up %d down %d left %d right %d, axes x %.2f y %.2f; %d change calls from iOS since the last line\n",
            where, r.up, r.down, r.left, r.right, r.dpad_x, r.dpad_y, g_change_calls - calls);
    calls = g_change_calls;
}

// Sends the controller's state to the game; without a controller, everything is released. Returns the buttons.
// Xbox, PlayStation and MFi controllers all come as an extended gamepad, with the buttons by position.
// Away from the game (active false) everything is released too: iOS does not say what is let go of meanwhile.
// `raw`, if given, gets the reading for the start screen.
static uint16_t SendPad(bool active, start_menu::Raw* raw = nullptr) {
    GCController* controller = CurrentController();
    GCExtendedGamepad* g = controller.extendedGamepad;
    const start_menu::Raw r = ReadRaw(active ? g : nil);
    if (raw) *raw = r;
    static __weak GCController* last;
    static uint32_t serial = 0;
    static bool fresh = true;              // no reading of this controller yet
    static float rest[2];
    if (controller != last) last = controller, serial++, fresh = true;
    if (!g || !active) {
        hm_set_pad(g != nil, 0, 0, 0, 0, 0, 0, 0);
        return 0;
    }
    uint16_t buttons = 0;
    const auto add = [&buttons](GCControllerButtonInput* b, uint16_t bit) { if (b.isPressed) buttons |= bit; };
    // A direction of the d-pad is its button or its axis, whichever says so.
    const start_menu::Directions d = start_menu::dpad(r);
    if (d.up) buttons |= kUp;
    if (d.down) buttons |= kDown;
    if (d.left) buttons |= kLeft;
    if (d.right) buttons |= kRight;
    add(g.buttonA, kA); add(g.buttonB, kB); add(g.buttonX, kX); add(g.buttonY, kY);
    add(g.leftShoulder, kLB); add(g.rightShoulder, kRB);
    add(g.leftThumbstickButton, kLeftStick); add(g.rightThumbstickButton, kRightStick);
    // Back is what pauses the game, so a controller with only a menu button gets that; the game takes A for Start.
    add(g.buttonMenu, g.buttonOptions ? kStart : kBack);
    add(g.buttonOptions, kBack);
    const uint8_t lt = FromRest(g.leftTrigger.value, rest[0], fresh), rt = FromRest(g.rightTrigger.value, rest[1], fresh);
    fresh = false;
    // The game's menus and walking only read the left stick, so the direction pad moves it as well.
    const float dx = r.dpad_x != 0 ? r.dpad_x : (float)d.right - (float)d.left;
    const float dy = r.dpad_y != 0 ? r.dpad_y : (float)d.up - (float)d.down;
    const bool dpad = dx != 0 || dy != 0;
    hm_set_pad(true, buttons, lt, rt,
               Axis(dpad ? dx : g.leftThumbstick.xAxis.value), Axis(dpad ? dy : g.leftThumbstick.yAxis.value),
               Axis(g.rightThumbstick.xAxis.value), Axis(g.rightThumbstick.yAxis.value));
    LogPad(g, buttons, lt, rt, serial);
    return buttons;
}

// Plays the game's rumble on the phone itself. Does nothing on devices without haptics, such as iPads.
@interface Vibration : NSObject
- (void)setLow:(float)low high:(float)high;    // the pad's heavy and light motor, 0..1
- (void)prepare;                               // so that the first rumble does not wait for the engine
- (void)stop;                                  // the engine rests by itself when idle
@end
@implementation Vibration {
    CHHapticEngine* _engine;
    id<CHHapticAdvancedPatternPlayer> _player;
    float _low, _high;
    bool _playing;
    CFTimeInterval _retryAt;                   // after a failure, not before this time
}
- (instancetype)init {
    if (!(self = [super init])) return nil;
    if (!CHHapticEngine.capabilitiesForHardware.supportsHaptics) return self;
    NSError* error = nil;
    _engine = [[CHHapticEngine alloc] initAndReturnError:&error];
    if (!_engine) {
        fprintf(stderr, "[vibration] %s\n", error.localizedDescription.UTF8String);
        return self;
    }
    _engine.playsHapticsOnly = YES;            // keeps it away from the game's sound
    _engine.autoShutdownEnabled = YES;
    // iOS can stop or reset the engine; the next change of strength then starts it afresh.
    __weak Vibration* weak = self;
    _engine.stoppedHandler = ^(CHHapticEngineStoppedReason) {
        dispatch_async(dispatch_get_main_queue(), ^{ [weak forget]; });
    };
    _engine.resetHandler = ^{ dispatch_async(dispatch_get_main_queue(), ^{ [weak forget]; }); };
    return self;
}
- (void)forget {
    _player = nil;
    _playing = false;
    _low = _high = 0;
}
- (bool)play {
    NSError* error = nil;
    if (![_engine startAndReturnError:&error]) return false;   // does nothing while it runs
    if (!_player) {
        CHHapticEventParameter* intensity = [[CHHapticEventParameter alloc] initWithParameterID:CHHapticEventParameterIDHapticIntensity value:1];
        CHHapticEventParameter* sharpness = [[CHHapticEventParameter alloc] initWithParameterID:CHHapticEventParameterIDHapticSharpness value:0];
        CHHapticEvent* event = [[CHHapticEvent alloc] initWithEventType:CHHapticEventTypeHapticContinuous
                                                             parameters:@[ intensity, sharpness ] relativeTime:0 duration:20];
        CHHapticPattern* pattern = [[CHHapticPattern alloc] initWithEvents:@[ event ] parameters:@[] error:&error];
        if (!pattern) return false;
        _player = [_engine createAdvancedPlayerWithPattern:pattern error:&error];
        _player.loopEnabled = YES;
    }
    return _player && [_player startAtTime:CHHapticTimeImmediate error:&error];
}
- (void)prepare {
    [_engine startWithCompletionHandler:^(NSError* error) {
        if (error) fprintf(stderr, "[vibration] %s\n", error.localizedDescription.UTF8String);
    }];
}
- (void)setLow:(float)low high:(float)high {
    if (!_engine || (low == _low && high == _high)) return;
    NSError* error = nil;
    if (low <= 0 && high <= 0) {
        if (_playing) [_player stopAtTime:CHHapticTimeImmediate error:&error];
        _playing = false;
        _low = _high = 0;
        return;
    }
    if (!_playing) {
        if (CACurrentMediaTime() < _retryAt) return;
        if (![self play]) {
            _retryAt = CACurrentMediaTime() + 2;
            [self forget];
            return;
        }
    }
    _playing = true;
    _low = low;
    _high = high;
    // One actuator for two motors: as strong as the stronger one, and sharper the more the light motor has the say.
    CHHapticDynamicParameter* intensity = [[CHHapticDynamicParameter alloc]
        initWithParameterID:CHHapticDynamicParameterIDHapticIntensityControl value:std::max(low, high * 0.7f) relativeTime:0];
    CHHapticDynamicParameter* sharpness = [[CHHapticDynamicParameter alloc]
        initWithParameterID:CHHapticDynamicParameterIDHapticSharpnessControl value:0.8f * high / (low + high) relativeTime:0];
    [_player sendParameters:@[ intensity, sharpness ] atTime:CHHapticTimeImmediate error:&error];
}
- (void)stop {
    [self setLow:0 high:0];
}
@end

#pragma mark - The game's files

// HotlineMiami_Original.exe, in any case, in Documents or up to two folders deep.
static NSString* FindGame(NSString* folder, int depth) {
    NSFileManager* fm = NSFileManager.defaultManager;
    NSArray<NSString*>* names = [[fm contentsOfDirectoryAtPath:folder error:nil] sortedArrayUsingSelector:@selector(compare:)];
    for (NSString* name in names)
        if ([name caseInsensitiveCompare:@"HotlineMiami_Original.exe"] == NSOrderedSame)
            return [folder stringByAppendingPathComponent:name];
    if (depth == 0) return nil;
    for (NSString* name in names) {
        NSString* path = [folder stringByAppendingPathComponent:name];
        BOOL directory = NO;
        if ([fm fileExistsAtPath:path isDirectory:&directory] && directory)
            if (NSString* found = FindGame(path, depth - 1)) return found;
    }
    return nil;
}

static NSString* LogTail() {
    fflush(stdout);
    fflush(stderr);
    NSData* data = [NSData dataWithContentsOfFile:LogPath()];
    NSString* text = data ? [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding] : nil;
    if (data && !text) text = [[NSString alloc] initWithData:data encoding:NSISOLatin1StringEncoding];
    NSArray<NSString*>* lines = [text componentsSeparatedByString:@"\n"];
    if (lines.count > 10) lines = [lines subarrayWithRange:NSMakeRange(lines.count - 10, 10)];
    return [lines componentsJoinedByString:@"\n"] ?: @"";
}

#pragma mark - Screen

// The start screen's controls are worked by this app's own reading of the controller. UIKit must neither move a
// focus over them nor press them itself when a controller is used, so they cannot take the focus. Touch still works.
@interface PlainButton : UIButton
@end
@implementation PlainButton
- (BOOL)canBecomeFocused { return NO; }
@end
@interface PlainSwitch : UISwitch
@end
@implementation PlainSwitch
- (BOOL)canBecomeFocused { return NO; }
@end

// GCEventViewController: with its controllerUserInteractionEnabled at NO (the default) the controller's presses do
// not go through UIKit's events and responders at all, only to GameController, which this app reads.
@interface GameViewController : GCEventViewController
- (void)gameEnded:(int32_t)code;
- (void)setActive:(bool)active;
@end

static __weak GameViewController* g_controller;
static std::string g_exe;

static void* GameThread(void*) {
    pthread_setname_np("game");
    const int32_t code = hm_start(g_exe.c_str());
    dispatch_async(dispatch_get_main_queue(), ^{ [g_controller gameEnded:code]; });
    return nullptr;
}

@implementation GameViewController {
    GameView* _game;
    UIStackView* _menu;                    // the start screen, and later the error screen
    UILabel* _title;
    UILabel* _text;
    UIButton* _button;                     // Play, or Check again
    UIStackView* _skipRow;                 // Skip intro videos
    UISwitch* _skipSwitch;
    UIStackView* _vibrationRow;
    UISwitch* _vibrationSwitch;
    UILabel* _status;
    int _selected;                         // with the pad: 0 the button, 1 skip intro videos, 2 the vibration switch
    start_menu::Menu _pad;                 // moves _selected, from the controller as read on every frame
    NSString* _exe;
    UILabel* _note;
    GCController* _controller;
    Vibration* _vibration;
    uint16_t _buttons;
    bool _active;
    CGSize _pixels;
    bool _started, _ended;
}

- (UIInterfaceOrientationMask)supportedInterfaceOrientations { return UIInterfaceOrientationMaskLandscape; }
- (BOOL)prefersStatusBarHidden { return YES; }
- (BOOL)prefersHomeIndicatorAutoHidden { return NO; }
// With this the home indicator dims and a swipe near an edge first belongs to the game.
- (UIRectEdge)preferredScreenEdgesDeferringSystemGestures { return UIRectEdgeAll; }

- (void)viewDidLoad {
    [super viewDidLoad];
    g_controller = self;
    self.view.backgroundColor = UIColor.blackColor;
    self.controllerUserInteractionEnabled = NO;
    // The same wish in the newer form: controller events for this view go to GameController only.
    if (@available(iOS 18.0, *)) {
        GCEventInteraction* events = [[GCEventInteraction alloc] init];
        events.handledEventTypes = GCUIEventTypeGamepad;
        [self.view addInteraction:events];
    }

    _game = [[GameView alloc] initWithFrame:self.view.bounds];
    _game.autoresizingMask = UIViewAutoresizingFlexibleWidth | UIViewAutoresizingFlexibleHeight;
    _game.userInteractionEnabled = NO;
    CAEAGLLayer* layer = (CAEAGLLayer*)_game.layer;
    layer.opaque = YES;
    layer.drawableProperties = @{kEAGLDrawablePropertyRetainedBacking : @NO,
                                 kEAGLDrawablePropertyColorFormat : kEAGLColorFormatRGBA8};
    g_layer = layer;
    [self.view addSubview:_game];

    _vibration = [[Vibration alloc] init];
    _title = [[UILabel alloc] init];
    _title.font = [UIFont systemFontOfSize:28 weight:UIFontWeightBold];
    _title.textColor = UIColor.whiteColor;
    _title.textAlignment = NSTextAlignmentCenter;
    _text = [[UILabel alloc] init];
    _text.font = [UIFont systemFontOfSize:15];
    _text.textColor = [UIColor colorWithWhite:0.85 alpha:1];
    _text.numberOfLines = 0;
    [_text setContentCompressionResistancePriority:UILayoutPriorityDefaultLow forAxis:UILayoutConstraintAxisVertical];
    _button = [PlainButton buttonWithType:UIButtonTypeSystem];
    _button.titleLabel.font = [UIFont systemFontOfSize:22 weight:UIFontWeightSemibold];
    _button.layer.cornerRadius = 10;
    [_button.heightAnchor constraintEqualToConstant:48].active = YES;
    [_button addTarget:self action:@selector(pressButton) forControlEvents:UIControlEventTouchUpInside];
    // A row with a name on the left and a switch on the right.
    const auto row = [self](NSString* name, NSString* key, SEL changed, UISwitch* __strong* control) {
        UILabel* label = [[UILabel alloc] init];
        label.text = name;
        label.font = [UIFont systemFontOfSize:18];
        label.textColor = UIColor.whiteColor;
        *control = [[PlainSwitch alloc] init];
        (*control).on = [NSUserDefaults.standardUserDefaults boolForKey:key];
        [*control addTarget:self action:changed forControlEvents:UIControlEventValueChanged];
        UIStackView* r = [[UIStackView alloc] initWithArrangedSubviews:@[ label, *control ]];
        r.alignment = UIStackViewAlignmentCenter;
        r.layoutMargins = UIEdgeInsetsMake(8, 14, 8, 14);
        r.layoutMarginsRelativeArrangement = YES;
        r.layer.cornerRadius = 10;
        return r;
    };
    _skipRow = row(@"Skip intro videos", kSkipIntroKey, @selector(skipChanged), &_skipSwitch);
    _vibrationRow = row(@"Vibration", kVibrationKey, @selector(vibrationChanged), &_vibrationSwitch);
    _vibrationRow.hidden = !CHHapticEngine.capabilitiesForHardware.supportsHaptics;
    _status = [[UILabel alloc] init];
    _status.font = [UIFont systemFontOfSize:15];
    _status.textColor = [UIColor colorWithWhite:0.7 alpha:1];
    _status.textAlignment = NSTextAlignmentCenter;
    _menu = [[UIStackView alloc] initWithArrangedSubviews:@[ _title, _text, _button, _skipRow, _vibrationRow, _status ]];
    _menu.axis = UILayoutConstraintAxisVertical;
    _menu.spacing = 14;
    _menu.translatesAutoresizingMaskIntoConstraints = NO;
    [self.view addSubview:_menu];
    _note = [[UILabel alloc] init];
    _note.text = @"Connect a controller";
    _note.font = [UIFont systemFontOfSize:20 weight:UIFontWeightSemibold];
    _note.textColor = UIColor.whiteColor;
    _note.textAlignment = NSTextAlignmentCenter;
    _note.backgroundColor = [UIColor colorWithWhite:0.1 alpha:0.85];
    _note.layer.cornerRadius = 12;
    _note.layer.masksToBounds = YES;
    _note.hidden = YES;
    _note.translatesAutoresizingMaskIntoConstraints = NO;
    [self.view addSubview:_note];
    UILayoutGuide* safe = self.view.safeAreaLayoutGuide;
    NSLayoutConstraint* width = [_menu.widthAnchor constraintEqualToConstant:560];
    width.priority = UILayoutPriorityDefaultHigh;
    [NSLayoutConstraint activateConstraints:@[
        [_menu.centerXAnchor constraintEqualToAnchor:safe.centerXAnchor],
        [_menu.centerYAnchor constraintEqualToAnchor:safe.centerYAnchor],
        [_menu.widthAnchor constraintLessThanOrEqualToAnchor:safe.widthAnchor constant:-40], width,
        [_menu.heightAnchor constraintLessThanOrEqualToAnchor:safe.heightAnchor],
        [_note.centerXAnchor constraintEqualToAnchor:safe.centerXAnchor],
        [_note.topAnchor constraintEqualToAnchor:safe.topAnchor constant:20],
        [_note.widthAnchor constraintEqualToConstant:260],
        [_note.heightAnchor constraintEqualToConstant:48],
    ]];

    NSNotificationCenter* nc = NSNotificationCenter.defaultCenter;
    [nc addObserver:self selector:@selector(controllerConnected:) name:GCControllerDidConnectNotification object:nil];
    [nc addObserver:self selector:@selector(controllerGone:) name:GCControllerDidDisconnectNotification object:nil];
    [nc addObserver:self selector:@selector(controllersChanged) name:GCControllerDidBecomeCurrentNotification object:nil];
    [self check];
    [self controllersChanged];
    CADisplayLink* link = [CADisplayLink displayLinkWithTarget:self selector:@selector(tick)];
    link.preferredFrameRateRange = CAFrameRateRangeMake(60, 60, 60);
    [link addToRunLoop:NSRunLoop.mainRunLoop forMode:NSRunLoopCommonModes];
}

- (void)viewDidLayoutSubviews {
    [super viewDidLayoutSubviews];
    const CGFloat scale = self.view.window.screen.nativeScale;
    if (scale == 0) return;                // not on screen yet
    _game.contentScaleFactor = scale;
    const CGSize pixels = CGSizeMake(std::lround(_game.bounds.size.width * scale), std::lround(_game.bounds.size.height * scale));
    if (!CGSizeEqualToSize(pixels, _pixels)) {
        _pixels = pixels;
        hm_resize((uint32_t)pixels.width, (uint32_t)pixels.height);
        g_layer_resized = true;
    }
}

// Looks for the game and shows the start screen accordingly.
- (void)check {
    _exe = FindGame(Documents(), 2);
    if (_exe) {
        _title.text = @"HM Player";
        _text.text = nil;
        [_button setTitle:@"Play" forState:UIControlStateNormal];
    } else {
        _title.text = @"Copy the game to this device";
        _text.text = @"Unofficial. Needs your own Steam copy of Hotline Miami; no game files are included.\n"
                      "1. On the computer, open Steam's folder steamapps/common.\n"
                      "2. Copy the whole hotline_miami folder (with HotlineMiami_Original.exe) into this app: in iTunes or "
                      "Finder under File Sharing, or in the Files app under On My iPhone > HM Player.\n"
                      "3. When everything is copied, choose Check again.";
        [_button setTitle:@"Check again" forState:UIControlStateNormal];
    }
    _text.hidden = _exe != nil;
    [self showSelection];
}

- (void)showSelection {
    const auto colour = [](bool selected) { return [UIColor colorWithWhite:1 alpha:selected ? 0.22 : 0.07]; };
    const bool pad = _controller != nil;   // without a controller there is nothing to select with
    _button.backgroundColor = colour(!pad || _selected == 0);
    _skipRow.backgroundColor = colour(pad && _selected == 1);
    _vibrationRow.backgroundColor = colour(pad && _selected == 2);
}

- (void)pressButton {
    if (_started) return;
    if (!_exe || ![NSFileManager.defaultManager fileExistsAtPath:_exe]) {
        [self check];
        return;
    }
    if (_pixels.width > 0) [self startGame];
}

- (void)skipChanged {
    const BOOL on = _skipSwitch.on;
    [NSUserDefaults.standardUserDefaults setBool:on forKey:kSkipIntroKey];
    fprintf(stderr, "[intro] skip %s\n", on ? "on" : "off");
}

// The game shows its two logos when there is no file called "skip" in its folder, and then makes that file itself.
// So with the switch on the file is made before the first start, and with it off the file is taken away each time.
- (void)applySkip {
    NSString* file = [_exe.stringByDeletingLastPathComponent stringByAppendingPathComponent:@"skip"];
    NSFileManager* fm = NSFileManager.defaultManager;
    const BOOL on = _skipSwitch.on;
    const BOOL done = on ? [fm fileExistsAtPath:file] || [fm createFileAtPath:file contents:NSData.data attributes:nil]
                         : ![fm fileExistsAtPath:file] || [fm removeItemAtPath:file error:nil];
    fprintf(stderr, "[intro] skip %s%s\n", on ? "on" : "off", done ? "" : ", but the game's folder could not be changed");
}

- (void)vibrationChanged {
    const BOOL on = _vibrationSwitch.on;
    [NSUserDefaults.standardUserDefaults setBool:on forKey:kVibrationKey];
    [_vibration stop];
    if (!on) return;
    // A short sample, so the switch can be felt.
    [_vibration setLow:0.8f high:0.4f];
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 200 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{
        if (!self->_started) [self->_vibration stop];
    });
}

- (void)startGame {
    _menu.hidden = YES;
    _started = true;
    if (_vibrationSwitch.on) [_vibration prepare];
    [self updatePause];
    [self applySkip];
    g_exe = _exe.fileSystemRepresentation;
    fprintf(stderr, "starting %s at %.0fx%.0f\n", g_exe.c_str(), _pixels.width, _pixels.height);
    pthread_attr_t attr;
    pthread_attr_init(&attr);
    pthread_attr_setstacksize(&attr, 64u << 20);
    pthread_attr_setdetachstate(&attr, PTHREAD_CREATE_DETACHED);
    pthread_attr_set_qos_class_np(&attr, QOS_CLASS_USER_INTERACTIVE, 0);
    pthread_t thread;
    const int error = pthread_create(&thread, &attr, GameThread, nullptr);
    pthread_attr_destroy(&attr);
    if (error) [self gameEnded:error];
}

- (void)gameEnded:(int32_t)code {
    if (code == 0) {                       // the player chose to quit
        fflush(stdout);
        _exit(0);                          // not exit(): the sound thread still runs
    }
    _ended = true;
    [_vibration stop];
    _note.hidden = YES;
    _title.text = @"The game stopped";
    _text.font = [UIFont monospacedSystemFontOfSize:10 weight:UIFontWeightRegular];
    _text.text = [@"Close the app and open it again. The full log is hm-player.log in the app's folder.\n\n"
        stringByAppendingString:LogTail()];
    _text.hidden = NO;
    _button.hidden = _skipRow.hidden = _vibrationRow.hidden = _status.hidden = YES;
    _menu.hidden = NO;
}

// Reads the controller at once, outside the frame's reading: when it goes away or the app is left, everything that
// was held is released.
- (void)padChanged {
    _buttons = SendPad(_active);
}

// The start screen, from one reading of the controller: up and down select (d-pad or left stick), A chooses, left and
// right flip a switch, Start (or a lone menu button) is the main button.
- (void)startScreen:(const start_menu::Raw&)raw {
    const start_menu::Result r = _pad.poll(raw, _vibrationRow.hidden ? 2 : 3);
    const bool other = r.selected != _selected;
    _selected = r.selected;
    if (r.what[0])
        fprintf(stderr, "[start] %s, row %d (d-pad %d%d%d%d axes %.2f %.2f, stick %.2f %.2f, A %d, menu %d%d)\n", r.what, r.selected,
                raw.up, raw.down, raw.left, raw.right, raw.dpad_x, raw.dpad_y, raw.stick_x, raw.stick_y, raw.a, raw.start, raw.back);
    if (other) [self showSelection];
    if (r.main) {
        [self pressButton];
    } else if (r.chosen > 0 || r.side > 0) {
        const int row = r.chosen > 0 ? r.chosen : r.side;
        UISwitch* s = row == 1 ? _skipSwitch : _vibrationSwitch;
        [s setOn:!s.on animated:YES];
        if (row == 1) [self skipChanged]; else [self vibrationChanged];
    }
}

- (void)controllerConnected:(NSNotification*)n {
    if (n.object == g_gone) g_gone = nil;
    [self controllersChanged];
}

- (void)controllerGone:(NSNotification*)n {
    g_gone = n.object;
    [self controllersChanged];
}

// Also runs when another controller becomes the one in use.
- (void)controllersChanged {
    for (GCController* c in GCController.controllers) {
        if (!c.extendedGamepad) continue;
        // Nothing is taken from these calls: they can be missing. The controller is read on every frame, in `tick`.
        c.extendedGamepad.valueChangedHandler = ^(GCExtendedGamepad*, GCControllerElement*) { g_change_calls++; };
        // Home, Share and Menu belong to the game while it runs, where iOS allows it.
        for (GCControllerButtonInput* b in c.physicalInputProfile.allButtons)
            b.preferredSystemGestureState = GCSystemGestureStateDisabled;
    }
    GCController* now = CurrentController();
    if (now != _controller) {
        _controller = now;
        _pad.reset();                      // what is held on another controller is no press
        fprintf(stderr, "[pad] %s\n", now ? (now.vendorName ?: @"controller").UTF8String : "none");
    }
    _status.text = now ? [NSString stringWithFormat:@"Controller: %@", now.vendorName ?: @"connected"]
                       : @"No controller connected. The game needs one.";
    [self showSelection];
    [self updatePause];
    [self padChanged];                     // releases everything that was held when a controller goes away
}

// Runs 60 times a second: reads the controller, and follows what the game last asked of the pad's motors.
- (void)tick {
    if (_ended) return;
    start_menu::Raw raw;
    _buttons = SendPad(_active, &raw);     // read here, on the start screen too: never taken from iOS's change calls
    LogDpad(raw, _started ? "game" : "start screen");
    if (!_started) {
        if (_active && _controller) [self startScreen:raw];
        return;
    }
    uint16_t low = 0, high = 0;
    if (_active && _controller && _vibrationSwitch.on) hm_get_rumble(&low, &high);
    [_vibration setLow:low / 65535.0f high:high / 65535.0f];
}

// The game stands still in the background and while there is nothing to play it with.
- (void)updatePause {
    _note.hidden = !_started || _ended || _controller != nil;
    hm_pause(!_active || !_controller);    // when pausing, returns once the game has stopped using the GPU
}

- (void)setActive:(bool)active {
    _active = active;
    _pad.reset();                          // what was pressed while away is no press
    if (!active) [_vibration stop];
    [self updatePause];
    if (!active) {
        [self padChanged];                 // releases everything
        return;
    }
    if (!_started) [self check];           // the game may have been copied in the meantime
    if (_started && !_ended && _vibrationSwitch.on) [_vibration prepare];
    [self padChanged];
}
@end

#pragma mark - App

@interface SceneDelegate : UIResponder <UIWindowSceneDelegate>
@property(nonatomic, strong) UIWindow* window;
@end
@implementation SceneDelegate
- (void)scene:(UIScene*)scene willConnectToSession:(UISceneSession*)session options:(UISceneConnectionOptions*)options {
    self.window = [[UIWindow alloc] initWithWindowScene:(UIWindowScene*)scene];
    self.window.rootViewController = [[GameViewController alloc] init];
    [self.window makeKeyAndVisible];
}
- (void)sceneDidBecomeActive:(UIScene*)scene {
    [AVAudioSession.sharedInstance setActive:YES error:nil];
    [g_controller setActive:true];
}
- (void)sceneWillResignActive:(UIScene*)scene {
    [g_controller setActive:false];
}
// A second wait, should the game have been in the middle of loading: using the GPU after this ends the app.
- (void)sceneDidEnterBackground:(UIScene*)scene {
    [g_controller setActive:false];
}
@end

@interface AppDelegate : UIResponder <UIApplicationDelegate>
@end
@implementation AppDelegate
- (BOOL)application:(UIApplication*)app didFinishLaunchingWithOptions:(NSDictionary*)options {
    app.idleTimerDisabled = YES;
    [NSUserDefaults.standardUserDefaults registerDefaults:@{kVibrationKey : @YES, kSkipIntroKey : @YES}];
    // Playback: sound also with the ring switch on silent.
    NSError* error = nil;
    AVAudioSession* audio = AVAudioSession.sharedInstance;
    if (![audio setCategory:AVAudioSessionCategoryPlayback error:&error] || ![audio setActive:YES error:&error])
        fprintf(stderr, "[audio] session: %s\n", error.localizedDescription.UTF8String);
    [NSNotificationCenter.defaultCenter addObserverForName:AVAudioSessionInterruptionNotification
                                                    object:audio
                                                     queue:NSOperationQueue.mainQueue
                                                usingBlock:^(NSNotification* n) {
        if ([n.userInfo[AVAudioSessionInterruptionTypeKey] unsignedIntegerValue] != AVAudioSessionInterruptionTypeEnded) return;
        [AVAudioSession.sharedInstance setActive:YES error:nil];
        hm_audio_restart();
    }];
    return YES;
}
- (UISceneConfiguration*)application:(UIApplication*)app
    configurationForConnectingSceneSession:(UISceneSession*)session
                                   options:(UISceneConnectionOptions*)options {
    UISceneConfiguration* c = [[UISceneConfiguration alloc] initWithName:nil sessionRole:session.role];
    c.delegateClass = SceneDelegate.class;
    return c;
}
@end

int main(int argc, char* argv[]) {
    @autoreleasepool {
        // The log is a file next to the game's folder; the previous one is kept, for crashes.
        if (!isatty(STDERR_FILENO)) {
            NSString* log = LogPath();
            rename(log.fileSystemRepresentation, [log stringByAppendingString:@".old"].fileSystemRepresentation);
            if (freopen(log.fileSystemRepresentation, "w", stdout)) dup2(fileno(stdout), STDERR_FILENO);
            setvbuf(stdout, nullptr, _IOLBF, 0);
        }
        return UIApplicationMain(argc, argv, nil, NSStringFromClass(AppDelegate.class));
    }
}

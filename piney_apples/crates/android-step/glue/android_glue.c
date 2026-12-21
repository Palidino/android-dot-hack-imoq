// android-step's side of NativeActivity, through the NDK's
// android_native_app_glue: the window's comings and goings handed to Rust,
// physical gamepads read into one pad, the app's folders and assets.
//
// Everything here runs on the glue's thread, which is also the one the game
// is drawn on: android_main calls the Rust runner, and the runner calls
// glue_poll once a frame (and while it waits), which runs the activity's
// commands and input events.

#include <android/asset_manager.h>
#include <android/configuration.h>
#include <jni.h>
#include <android/input.h>
#include <android/keycodes.h>
#include <android/log.h>
#include <android/native_activity.h>
#include <android/native_window.h>
#include <android/window.h>
#include <math.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include "android_native_app_glue.h"

// Rust's side (main.rs / present.rs).
extern void android_step_main(void);
extern void android_step_window_ready(ANativeWindow *window);
extern void android_step_window_lost(void);
extern void android_step_window_resized(ANativeWindow *window);

// The pad's buttons as glue_pad_read gives them (present.rs maps them to
// the PS2's): by position, as Android's gamepad keys are named (A the
// bottom face button, Y the top).
enum {
    PAD_A = 1 << 0,
    PAD_B = 1 << 1,
    PAD_X = 1 << 2,
    PAD_Y = 1 << 3,
    PAD_L1 = 1 << 4,
    PAD_R1 = 1 << 5,
    PAD_L2 = 1 << 6,
    PAD_R2 = 1 << 7,
    PAD_L3 = 1 << 8,
    PAD_R3 = 1 << 9,
    PAD_START = 1 << 10,
    PAD_SELECT = 1 << 11,
    PAD_UP = 1 << 12,
    PAD_DOWN = 1 << 13,
    PAD_LEFT = 1 << 14,
    PAD_RIGHT = 1 << 15,
};

static struct android_app *app;
static int resumed;
static int has_window;

// Buttons held as keys, and the axes last reported: the sticks (x, y,
// -1..1, down positive), the triggers (0..1) and the hat (-1, 0, 1).
static uint32_t keys;
static float lx, ly, rx, ry, lt, rt, hat_x, hat_y;
// Whether the right stick came as RX / RY (some pads) rather than Z / RZ.
static int right_as_rxy;
// A gamepad has been seen (for the log).
static int seen_pad;

// Fingers on the screen, by pointer id, in the window's pixels: the
// on-screen controls (touch.rs) read them each frame.
#define MAX_TOUCHES 10
struct touch {
    int32_t id;
    float x, y;
};
static struct touch touches[MAX_TOUCHES];
static int touch_count;

// Which was used last: 0 nothing yet, 1 a gamepad, 2 the touch screen (the
// on-screen controls show unless a pad was the last used).
static int input_mode;

static void touch_set(int32_t id, float x, float y) {
    for (int i = 0; i < touch_count; i++) {
        if (touches[i].id == id) {
            touches[i].x = x;
            touches[i].y = y;
            return;
        }
    }
    if (touch_count < MAX_TOUCHES) {
        touches[touch_count++] = (struct touch){id, x, y};
    }
}

static void touch_remove(int32_t id) {
    for (int i = 0; i < touch_count; i++) {
        if (touches[i].id == id) {
            touches[i] = touches[--touch_count];
            return;
        }
    }
}

static int32_t on_touch(AInputEvent *event) {
    int32_t action = AMotionEvent_getAction(event);
    int32_t kind = action & AMOTION_EVENT_ACTION_MASK;
    size_t index = (size_t)((action & AMOTION_EVENT_ACTION_POINTER_INDEX_MASK) >> AMOTION_EVENT_ACTION_POINTER_INDEX_SHIFT);
    input_mode = 2;
    switch (kind) {
    case AMOTION_EVENT_ACTION_DOWN:
    case AMOTION_EVENT_ACTION_POINTER_DOWN:
    case AMOTION_EVENT_ACTION_MOVE:
        // Every finger's place as of this event.
        for (size_t i = 0; i < AMotionEvent_getPointerCount(event); i++) {
            touch_set(AMotionEvent_getPointerId(event, i), AMotionEvent_getX(event, i), AMotionEvent_getY(event, i));
        }
        break;
    case AMOTION_EVENT_ACTION_POINTER_UP:
        touch_remove(AMotionEvent_getPointerId(event, index));
        break;
    case AMOTION_EVENT_ACTION_UP:
    case AMOTION_EVENT_ACTION_CANCEL:
        touch_count = 0;
        break;
    default:
        break;
    }
    return 1;
}

static uint32_t key_bit(int32_t code) {
    switch (code) {
    case AKEYCODE_BUTTON_A: return PAD_A;
    case AKEYCODE_BUTTON_B: return PAD_B;
    case AKEYCODE_BUTTON_X: return PAD_X;
    case AKEYCODE_BUTTON_Y: return PAD_Y;
    case AKEYCODE_BUTTON_L1: return PAD_L1;
    case AKEYCODE_BUTTON_R1: return PAD_R1;
    case AKEYCODE_BUTTON_L2: return PAD_L2;
    case AKEYCODE_BUTTON_R2: return PAD_R2;
    case AKEYCODE_BUTTON_THUMBL: return PAD_L3;
    case AKEYCODE_BUTTON_THUMBR: return PAD_R3;
    case AKEYCODE_BUTTON_START: return PAD_START;
    case AKEYCODE_MENU: return PAD_START;
    case AKEYCODE_BUTTON_SELECT: return PAD_SELECT;
    // Some pads' select / view / back button, and the phone's back: kept
    // from the activity (which would close), and SELECT to the game.
    case AKEYCODE_BACK: return PAD_SELECT;
    case AKEYCODE_DPAD_UP: return PAD_UP;
    case AKEYCODE_DPAD_DOWN: return PAD_DOWN;
    case AKEYCODE_DPAD_LEFT: return PAD_LEFT;
    case AKEYCODE_DPAD_RIGHT: return PAD_RIGHT;
    // Generic pads' numbered buttons, as Android names those it has no
    // layout for: the PS2's order.
    case AKEYCODE_BUTTON_1: return PAD_X;
    case AKEYCODE_BUTTON_2: return PAD_A;
    case AKEYCODE_BUTTON_3: return PAD_B;
    case AKEYCODE_BUTTON_4: return PAD_Y;
    default: return 0;
    }
}

static int32_t on_input(struct android_app *a, AInputEvent *event) {
    (void)a;
    int32_t source = AInputEvent_getSource(event);
    switch (AInputEvent_getType(event)) {
    case AINPUT_EVENT_TYPE_KEY: {
        uint32_t bit = key_bit(AKeyEvent_getKeyCode(event));
        if (!bit) {
            return 0;
        }
        if ((source & AINPUT_SOURCE_GAMEPAD) == AINPUT_SOURCE_GAMEPAD && !seen_pad) {
            seen_pad = 1;
            __android_log_print(ANDROID_LOG_INFO, "android-step", "gamepad: first button (device %d)", AInputEvent_getDeviceId(event));
        }
        int32_t action = AKeyEvent_getAction(event);
        if ((source & AINPUT_SOURCE_GAMEPAD) == AINPUT_SOURCE_GAMEPAD || (source & AINPUT_SOURCE_JOYSTICK) == AINPUT_SOURCE_JOYSTICK) {
            input_mode = 1;
        }
        if (action == AKEY_EVENT_ACTION_DOWN) {
            keys |= bit;
        } else if (action == AKEY_EVENT_ACTION_UP) {
            keys &= ~bit;
        }
        return 1;
    }
    case AINPUT_EVENT_TYPE_MOTION: {
        if ((source & AINPUT_SOURCE_TOUCHSCREEN) == AINPUT_SOURCE_TOUCHSCREEN) {
            return on_touch(event);
        }
        if ((source & AINPUT_SOURCE_JOYSTICK) != AINPUT_SOURCE_JOYSTICK) {
            return 0;
        }
        lx = AMotionEvent_getAxisValue(event, AMOTION_EVENT_AXIS_X, 0);
        ly = AMotionEvent_getAxisValue(event, AMOTION_EVENT_AXIS_Y, 0);
        float z = AMotionEvent_getAxisValue(event, AMOTION_EVENT_AXIS_Z, 0);
        float rz = AMotionEvent_getAxisValue(event, AMOTION_EVENT_AXIS_RZ, 0);
        float axrx = AMotionEvent_getAxisValue(event, AMOTION_EVENT_AXIS_RX, 0);
        float axry = AMotionEvent_getAxisValue(event, AMOTION_EVENT_AXIS_RY, 0);
        if (!right_as_rxy && z == 0 && rz == 0 && (axrx != 0 || axry != 0)) {
            right_as_rxy = 1;
        }
        if (right_as_rxy) {
            rx = axrx;
            ry = axry;
        } else {
            rx = z;
            ry = rz;
        }
        float l = AMotionEvent_getAxisValue(event, AMOTION_EVENT_AXIS_LTRIGGER, 0);
        float r = AMotionEvent_getAxisValue(event, AMOTION_EVENT_AXIS_RTRIGGER, 0);
        float brake = AMotionEvent_getAxisValue(event, AMOTION_EVENT_AXIS_BRAKE, 0);
        float gas = AMotionEvent_getAxisValue(event, AMOTION_EVENT_AXIS_GAS, 0);
        lt = fmaxf(l, brake);
        rt = fmaxf(r, gas);
        hat_x = AMotionEvent_getAxisValue(event, AMOTION_EVENT_AXIS_HAT_X, 0);
        hat_y = AMotionEvent_getAxisValue(event, AMOTION_EVENT_AXIS_HAT_Y, 0);
        // A stick pushed well over (not a resting stick's drift) counts as
        // the pad being used.
        if (fabsf(lx) > 0.5f || fabsf(ly) > 0.5f || fabsf(rx) > 0.5f || fabsf(ry) > 0.5f || lt > 0.5f || rt > 0.5f || fabsf(hat_x) > 0.5f || fabsf(hat_y) > 0.5f) {
            input_mode = 1;
        }
        return 1;
    }
    default:
        return 0;
    }
}

static void on_cmd(struct android_app *a, int32_t cmd) {
    switch (cmd) {
    case APP_CMD_INIT_WINDOW:
        if (a->window) {
            has_window = 1;
            android_step_window_ready(a->window);
        }
        break;
    case APP_CMD_TERM_WINDOW:
        // Before this returns the surface on it must be gone.
        has_window = 0;
        android_step_window_lost();
        break;
    case APP_CMD_WINDOW_RESIZED:
    case APP_CMD_CONFIG_CHANGED:
    case APP_CMD_CONTENT_RECT_CHANGED:
        // Turned, or the window's size changed: a surface of the new size.
        if (has_window && a->window) {
            android_step_window_resized(a->window);
        }
        break;
    case APP_CMD_RESUME:
        resumed = 1;
        break;
    case APP_CMD_PAUSE:
        resumed = 0;
        // Nothing held while away.
        keys = 0;
        touch_count = 0;
        lx = ly = rx = ry = lt = rt = hat_x = hat_y = 0;
        break;
    default:
        break;
    }
}

// The activity's commands and input so far. With `block`, also waits
// (asleep) while the app has no window or is paused, until it is back.
// Returns 1 when the system has asked the app to end.
int glue_poll(int block) {
    for (;;) {
        int waiting = block && !(has_window && resumed);
        struct android_poll_source *source = NULL;
        int events;
        int id = ALooper_pollOnce(waiting ? -1 : 0, NULL, &events, (void **)&source);
        if (id >= 0 && source) {
            source->process(app, source);
        }
        if (app->destroyRequested) {
            return 1;
        }
        if (id < 0 && !(block && !(has_window && resumed))) {
            return 0;
        }
    }
}

// Whether the app is showing and running (window there, resumed).
int glue_active(void) {
    return has_window && resumed;
}

// The pad: buttons (the PAD_ bits, the hat and triggers folded in) and the
// sticks as x, y, x, y in -1..1.
void glue_pad_read(uint32_t *buttons, float *sticks) {
    uint32_t b = keys;
    if (hat_x < -0.5f) b |= PAD_LEFT;
    if (hat_x > 0.5f) b |= PAD_RIGHT;
    if (hat_y < -0.5f) b |= PAD_UP;
    if (hat_y > 0.5f) b |= PAD_DOWN;
    if (lt > 0.4f) b |= PAD_L2;
    if (rt > 0.4f) b |= PAD_R2;
    *buttons = b;
    sticks[0] = lx;
    sticks[1] = ly;
    sticks[2] = rx;
    sticks[3] = ry;
}

// The fingers on the screen now (at most `max`), as id, x, y in the
// window's pixels; returns how many.
int glue_touches(struct touch *out, int max) {
    int n = touch_count < max ? touch_count : max;
    memcpy(out, touches, (size_t)n * sizeof(struct touch));
    return n;
}

// 0 nothing used yet, 1 a gamepad was the last used, 2 the touch screen.
int glue_input_mode(void) {
    return input_mode;
}

// The screen's density, in dots per inch (160 is Android's dp).
int glue_density(void) {
    int d = AConfiguration_getDensity(app->config);
    return d > 0 ? d : 160;
}

// The app's own folder on shared storage
// (/storage/emulated/0/Android/data/<package>/files): no permission needed,
// reachable by adb and over USB.
const char *glue_external_dir(void) {
    return app->activity->externalDataPath;
}

// The app's folder on every storage volume mounted, one a line: the device's
// shared storage first, then removable ones (SD cards, USB drives), as
// Context.getExternalFilesDirs gives them (which also makes each folder: an
// app may not make it itself on a removable card). NativeActivity has no
// such field, so it is asked through JNI. NULL if the call failed.
static char *external_dirs;

const char *glue_external_dirs(void) {
    if (external_dirs) {
        return external_dirs;
    }
    JavaVM *vm = app->activity->vm;
    JNIEnv *env = NULL;
    if ((*vm)->AttachCurrentThread(vm, &env, NULL) != JNI_OK) {
        return NULL;
    }
    jobject activity = app->activity->clazz;
    jclass context = (*env)->GetObjectClass(env, activity);
    jmethodID dirs_id = (*env)->GetMethodID(env, context, "getExternalFilesDirs", "(Ljava/lang/String;)[Ljava/io/File;");
    jobjectArray dirs = dirs_id ? (jobjectArray)(*env)->CallObjectMethod(env, activity, dirs_id, NULL) : NULL;
    if ((*env)->ExceptionCheck(env)) {
        (*env)->ExceptionClear(env);
        dirs = NULL;
    }
    size_t len = 0, cap = 1024;
    char *out = calloc(cap, 1);
    if (dirs && out) {
        jclass file = (*env)->FindClass(env, "java/io/File");
        jmethodID path_id = (*env)->GetMethodID(env, file, "getAbsolutePath", "()Ljava/lang/String;");
        jsize n = (*env)->GetArrayLength(env, dirs);
        for (jsize i = 0; i < n; i++) {
            // A volume listed but not mounted now comes as null.
            jobject dir = (*env)->GetObjectArrayElement(env, dirs, i);
            if (!dir) {
                continue;
            }
            jstring path = (jstring)(*env)->CallObjectMethod(env, dir, path_id);
            if (path && !(*env)->ExceptionCheck(env)) {
                const char *text = (*env)->GetStringUTFChars(env, path, NULL);
                size_t add = strlen(text) + 1;
                if (len + add + 1 > cap) {
                    cap = 2 * (len + add + 1);
                    out = realloc(out, cap);
                }
                memcpy(out + len, text, add - 1);
                len += add;
                out[len - 1] = '\n';
                out[len] = 0;
                (*env)->ReleaseStringUTFChars(env, path, text);
            }
            (*env)->ExceptionClear(env);
            (*env)->DeleteLocalRef(env, dir);
            if (path) {
                (*env)->DeleteLocalRef(env, path);
            }
        }
    }
    (*vm)->DetachCurrentThread(vm);
    external_dirs = out;
    return out;
}

// ---- Cross saves (cloud.rs) ----------------------------------------------

// `url` opened in the browser (an ACTION_VIEW intent). 0 when started.
int glue_open_url(const char *url) {
    JavaVM *vm = app->activity->vm;
    JNIEnv *env = NULL;
    if ((*vm)->AttachCurrentThread(vm, &env, NULL) != JNI_OK) {
        return 1;
    }
    int failed = 1;
    jclass uri_class = (*env)->FindClass(env, "android/net/Uri");
    jclass intent_class = (*env)->FindClass(env, "android/content/Intent");
    if (uri_class && intent_class) {
        jmethodID parse = (*env)->GetStaticMethodID(env, uri_class, "parse", "(Ljava/lang/String;)Landroid/net/Uri;");
        jmethodID make = (*env)->GetMethodID(env, intent_class, "<init>", "(Ljava/lang/String;Landroid/net/Uri;)V");
        jmethodID flags = (*env)->GetMethodID(env, intent_class, "addFlags", "(I)Landroid/content/Intent;");
        jstring text = (*env)->NewStringUTF(env, url);
        jstring action = (*env)->NewStringUTF(env, "android.intent.action.VIEW");
        jobject uri = (*env)->CallStaticObjectMethod(env, uri_class, parse, text);
        jobject intent = uri ? (*env)->NewObject(env, intent_class, make, action, uri) : NULL;
        if (intent && !(*env)->ExceptionCheck(env)) {
            // FLAG_ACTIVITY_NEW_TASK: the browser in a task of its own.
            jobject same = (*env)->CallObjectMethod(env, intent, flags, (jint)0x10000000);
            if (same) {
                (*env)->DeleteLocalRef(env, same);
            }
            jobject activity = app->activity->clazz;
            jclass context = (*env)->GetObjectClass(env, activity);
            jmethodID start = (*env)->GetMethodID(env, context, "startActivity", "(Landroid/content/Intent;)V");
            (*env)->CallVoidMethod(env, activity, start, intent);
            failed = (*env)->ExceptionCheck(env) ? 1 : 0;
        }
    }
    if ((*env)->ExceptionCheck(env)) {
        (*env)->ExceptionDescribe(env);
        (*env)->ExceptionClear(env);
        failed = 1;
    }
    (*vm)->DetachCurrentThread(vm);
    return failed;
}

// `text` put on the clipboard (labelled `label`). 0 when done.
int glue_copy_text(const char *label, const char *text) {
    JavaVM *vm = app->activity->vm;
    JNIEnv *env = NULL;
    if ((*vm)->AttachCurrentThread(vm, &env, NULL) != JNI_OK) {
        return 1;
    }
    int failed = 1;
    jobject activity = app->activity->clazz;
    jclass context = (*env)->GetObjectClass(env, activity);
    jmethodID service = (*env)->GetMethodID(env, context, "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;");
    jstring name = (*env)->NewStringUTF(env, "clipboard");
    jobject board = (*env)->CallObjectMethod(env, activity, service, name);
    jclass clip_class = (*env)->FindClass(env, "android/content/ClipData");
    if (board && clip_class && !(*env)->ExceptionCheck(env)) {
        jmethodID plain = (*env)->GetStaticMethodID(env, clip_class, "newPlainText",
                                                    "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/ClipData;");
        jobject clip = (*env)->CallStaticObjectMethod(env, clip_class, plain, (*env)->NewStringUTF(env, label),
                                                      (*env)->NewStringUTF(env, text));
        jclass board_class = (*env)->GetObjectClass(env, board);
        jmethodID set = (*env)->GetMethodID(env, board_class, "setPrimaryClip", "(Landroid/content/ClipData;)V");
        if (clip && set) {
            (*env)->CallVoidMethod(env, board, set, clip);
            failed = (*env)->ExceptionCheck(env) ? 1 : 0;
        }
    }
    if ((*env)->ExceptionCheck(env)) {
        (*env)->ExceptionDescribe(env);
        (*env)->ExceptionClear(env);
        failed = 1;
    }
    (*vm)->DetachCurrentThread(vm);
    return failed;
}

// The app's private folder, for when shared storage is not there.
const char *glue_internal_dir(void) {
    return app->activity->internalDataPath;
}

// An asset of the APK, read whole into a malloc'd buffer (glue_free it);
// NULL when it is not there.
void *glue_asset(const char *name, size_t *len) {
    AAsset *asset = AAssetManager_open(app->activity->assetManager, name, AASSET_MODE_BUFFER);
    if (!asset) {
        return NULL;
    }
    off_t n = AAsset_getLength(asset);
    void *buf = malloc((size_t)n);
    if (buf && AAsset_read(asset, buf, (size_t)n) != n) {
        free(buf);
        buf = NULL;
    }
    AAsset_close(asset);
    *len = (size_t)n;
    return buf;
}

void glue_free(void *p) {
    free(p);
}

// The activity closed (back to the launcher).
void glue_finish(void) {
    ANativeActivity_finish(app->activity);
}

void android_main(struct android_app *a) {
    app = a;
    a->onAppCmd = on_cmd;
    a->onInputEvent = on_input;
    // Full screen, and the screen kept on: a pad's input does not count as
    // touching it.
    ANativeActivity_setWindowFlags(a->activity, AWINDOW_FLAG_FULLSCREEN | AWINDOW_FLAG_KEEP_SCREEN_ON, 0);
    // The window first: the runner draws its splash at once.
    while (!(has_window && resumed)) {
        if (glue_poll(1)) {
            return;
        }
    }
    android_step_main();
}

/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
#include <jni.h>
#include <cstdint>
#include <cstddef>
#include <new>
#include <atomic>
#include <SDL.h>
#include <SDL_system.h>

namespace {
struct Ref {
    JNIEnv* env = static_cast<JNIEnv*>(SDL_AndroidGetJNIEnv());
    jobject activity = nullptr;
    jclass cls = nullptr;
    bool frame = false;
    Ref() {
        if (!env || env->PushLocalFrame(8) != JNI_OK) return;
        frame = true;
        activity = static_cast<jobject>(SDL_AndroidGetActivity());
        if (activity) cls = env->GetObjectClass(activity);
    }
    ~Ref() {
        if (env && env->ExceptionCheck()) {
            env->ExceptionDescribe();
            env->ExceptionClear();
        }
        if (frame) env->PopLocalFrame(nullptr);
    }
    jmethodID method(const char* name, const char* type) {
        return cls ? env->GetMethodID(cls, name, type) : nullptr;
    }
    bool ok() { return env && !env->ExceptionCheck(); }
};

struct Session { jlong token; };
std::atomic<int64_t> next_token{1};
}

// Reuse the SDL Activity bridge independently of movie playback.
extern "C" bool touchhle_vibrate(uint32_t duration_ms, int32_t amplitude) {
    Ref ref;
    jmethodID method = ref.method("nativeVibrate", "(JI)Z");
    if (!method) return false;
    jboolean requested = ref.env->CallBooleanMethod(
        ref.activity, method, static_cast<jlong>(duration_ms), static_cast<jint>(amplitude));
    return ref.ok() && requested == JNI_TRUE;
}

extern "C" void* touchhle_movie_start(SDL_Window*, const uint16_t* path, size_t path_len) {
    Ref ref;
    jmethodID method = ref.method("nativeMovieStart", "(Ljava/lang/String;J)Z");
    if (!method || path_len > INT32_MAX) return nullptr;
    jstring str = ref.env->NewString(reinterpret_cast<const jchar*>(path),
                                    static_cast<jsize>(path_len));
    if (!str) return nullptr;
    auto* session = new (std::nothrow) Session{next_token.fetch_add(1)};
    if (!session) return nullptr;
    jboolean started = ref.env->CallBooleanMethod(ref.activity, method, str, session->token);
    if (!ref.ok() || started != JNI_TRUE) {
        delete session;
        return nullptr;
    }
    return session;
}

extern "C" int touchhle_movie_poll(void* handle) {
    Ref ref;
    jmethodID method = ref.method("nativeMoviePoll", "(J)I");
    if (!method) return -1;
    jint state = ref.env->CallIntMethod(ref.activity, method, static_cast<Session*>(handle)->token);
    return ref.ok() ? state : -1;
}

extern "C" void touchhle_movie_pause(void* handle, int paused) {
    Ref ref;
    jmethodID method = ref.method("nativeMoviePause", "(JZ)V");
    if (method) ref.env->CallVoidMethod(ref.activity, method, static_cast<Session*>(handle)->token,
                                       static_cast<jboolean>(paused != 0));
}

extern "C" void touchhle_movie_stop(void* handle) {
    auto* session = static_cast<Session*>(handle);
    Ref ref;
    jmethodID method = ref.method("nativeMovieStop", "(J)V");
    if (method) ref.env->CallVoidMethod(ref.activity, method, session->token);
    delete session;
}

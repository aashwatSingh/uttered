// The speech library is C++ and may throw while it decodes. An exception that
// reaches Rust ends the process, so every call that can throw goes through
// here and comes back as an error message instead.

#include <cstdint>
#include <cstdio>
#include <exception>
#include <memory>
#include <stdexcept>
#include <string>

extern "C" {
const void *SherpaOnnxCreateOfflineRecognizer(const void *config);
void SherpaOnnxDestroyOfflineRecognizer(const void *recognizer);
const void *SherpaOnnxCreateOfflineStream(const void *recognizer);
const void *SherpaOnnxCreateOfflineStreamWithHotwords(const void *recognizer,
                                                      const char *hotwords);
void SherpaOnnxDestroyOfflineStream(const void *stream);
void SherpaOnnxAcceptWaveformOffline(const void *stream, int32_t sample_rate,
                                     const float *samples, int32_t n);
void SherpaOnnxOfflineStreamSetOption(const void *stream, const char *key,
                                      const char *value);
void SherpaOnnxDecodeOfflineStream(const void *recognizer, const void *stream);
const char *SherpaOnnxGetOfflineStreamResultAsJson(const void *stream);
void SherpaOnnxDestroyOfflineStreamResultJson(const char *json);

const void *SherpaOnnxCreateVoiceActivityDetector(const void *config,
                                                  float buffer_seconds);
void SherpaOnnxVoiceActivityDetectorAcceptWaveform(const void *vad,
                                                   const float *samples,
                                                   int32_t n);
int32_t SherpaOnnxVoiceActivityDetectorDetected(const void *vad);
void SherpaOnnxVoiceActivityDetectorClear(const void *vad);
void SherpaOnnxVoiceActivityDetectorReset(const void *vad);

// The start of ONNX Runtime's own C API. The order of its functions is fixed.
struct OrtApi {
  const void *create_status;
  const void *get_error_code;
  const char *(*GetErrorMessage)(const void *status);
  const void *(*CreateEnv)(int level, const char *id, void **env);
};
struct OrtApiBase {
  const OrtApi *(*GetApi)(uint32_t version);
};
const OrtApiBase *OrtGetApiBase();
}

namespace {

// ONNX Runtime, the engine inside the library, has one environment for the
// whole process. Its first user makes it and its last one destroys it, and
// while one thread is destroying it, no other can make a new one: opening a
// model failed when it met the end of the model before. So take part in it
// before anybody else does, and never leave: then nobody is ever the last.
//
// Throws when that fails, and tries again the next time.
void KeepEnvironment() {
  static void *const kept = [] {
    const OrtApi *api = OrtGetApiBase()->GetApi(1);
    if (!api) throw std::runtime_error("unknown version of ONNX Runtime");
    void *env = nullptr;
    // The level for errors and no name, as the library itself asks for.
    if (const void *status = api->CreateEnv(3, "", &env)) {
      throw std::runtime_error(std::string("ONNX Runtime: ") +
                               api->GetErrorMessage(status));
    }
    return env;
  }();
  (void)kept;
}

template <typename F>
int32_t Guarded(char *error, int32_t capacity, F &&call) {
  try {
    call();
    return 1;
  } catch (const std::exception &e) {
    if (error && capacity > 0) std::snprintf(error, capacity, "%s", e.what());
  } catch (...) {
    if (error && capacity > 0) {
      std::snprintf(error, capacity, "unknown native error");
    }
  }
  return 0;
}

struct StreamDeleter {
  void operator()(const void *stream) const {
    SherpaOnnxDestroyOfflineStream(stream);
  }
};

struct JsonDeleter {
  void operator()(const char *json) const {
    SherpaOnnxDestroyOfflineStreamResultJson(json);
  }
};

}  // namespace

extern "C" {

const void *uttered_recognizer_create(const void *config, char *error,
                                      int32_t capacity) {
  const void *recognizer = nullptr;
  Guarded(error, capacity, [&] {
    KeepEnvironment();
    recognizer = SherpaOnnxCreateOfflineRecognizer(config);
  });
  return recognizer;
}

void uttered_recognizer_destroy(const void *recognizer) {
  Guarded(nullptr, 0, [&] { SherpaOnnxDestroyOfflineRecognizer(recognizer); });
}

// Hands the result to `sink` as JSON. Returns 0 and fills `error` on failure.
int32_t uttered_recognizer_decode(const void *recognizer, const char *hotwords,
                                  const char *language, const float *samples,
                                  int32_t n, void (*sink)(void *, const char *),
                                  void *context, char *error,
                                  int32_t capacity) {
  return Guarded(error, capacity, [&] {
    std::unique_ptr<const void, StreamDeleter> stream(
        hotwords
            ? SherpaOnnxCreateOfflineStreamWithHotwords(recognizer, hotwords)
            : SherpaOnnxCreateOfflineStream(recognizer));
    if (language) {
      SherpaOnnxOfflineStreamSetOption(stream.get(), "language", language);
    }
    SherpaOnnxAcceptWaveformOffline(stream.get(), 16000, samples, n);
    SherpaOnnxDecodeOfflineStream(recognizer, stream.get());
    std::unique_ptr<const char, JsonDeleter> json(
        SherpaOnnxGetOfflineStreamResultAsJson(stream.get()));
    if (json) sink(context, json.get());
  });
}

const void *uttered_vad_create(const void *config, float buffer_seconds,
                               char *error, int32_t capacity) {
  const void *vad = nullptr;
  Guarded(error, capacity, [&] {
    KeepEnvironment();
    vad = SherpaOnnxCreateVoiceActivityDetector(config, buffer_seconds);
  });
  return vad;
}

// 1 for speech, 0 for none, -1 on failure.
int32_t uttered_vad_accept(const void *vad, const float *samples, int32_t n) {
  int32_t speech = 0;
  int32_t ok = Guarded(nullptr, 0, [&] {
    SherpaOnnxVoiceActivityDetectorAcceptWaveform(vad, samples, n);
    speech = SherpaOnnxVoiceActivityDetectorDetected(vad);
    SherpaOnnxVoiceActivityDetectorClear(vad);
  });
  return ok ? speech : -1;
}

void uttered_vad_reset(const void *vad) {
  Guarded(nullptr, 0, [&] { SherpaOnnxVoiceActivityDetectorReset(vad); });
}
}

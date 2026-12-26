// A small C interface to rlottie for src/motion.rs. No exception leaves it.

#include <cstddef>
#include <cstdint>
#include <memory>
#include <string>

#include "rlottie.h"

extern "C" {

rlottie::Animation *rustgram_lottie_open(const char *json, size_t length, size_t *frames, double *rate) {
    try {
        auto animation = rlottie::Animation::loadFromData(std::string(json, length), std::string(), std::string(), false);
        if (!animation) return nullptr;
        *frames = animation->totalFrame();
        *rate = animation->frameRate();
        return animation.release();
    } catch (...) {
        return nullptr;
    }
}

bool rustgram_lottie_draw(rlottie::Animation *animation, size_t frame, uint32_t *pixels, size_t width, size_t height) {
    try {
        animation->renderSync(frame, rlottie::Surface(pixels, width, height, width * 4));
        return true;
    } catch (...) {
        return false;
    }
}

void rustgram_lottie_close(rlottie::Animation *animation) {
    delete animation;
}

}
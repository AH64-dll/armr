// Private host-only GL state guard for a tightly-packed diagnostic read.
// Use only with a current context; guest glReadPixels must *not* use this.
#pragma once
#include <GLES2/gl2.h>
#include <cstdint>

namespace isomr::gles_detail {
// Host presentation/capture must inspect the draw surface rather than an
// unrelated guest READ framebuffer. GLES2 without a split-target extension
// has only one binding; on that driver the draw target is already the read
// target. The guest's read selection is restored on all exits.
class ReadFramebufferScope {
    GLint saved_ = 0;
    bool changed_ = false;
public:
    ReadFramebufferScope()=default;
    ReadFramebufferScope(const ReadFramebufferScope&)=delete;
    ReadFramebufferScope& operator=(const ReadFramebufferScope&)=delete;
    bool Begin(GLuint draw, std::uint32_t& guest_error) {
        for (unsigned n=0;;++n) {
            const auto e=glGetError();
            if (!e) break;
            if (!guest_error) guest_error=e;
            if (e==0x0507 || n==15) return false;
        }
        glGetIntegerv(0x8caa /*READ_FRAMEBUFFER_BINDING*/,&saved_);
        const auto e=glGetError();
        if (e==GL_INVALID_ENUM) return true;
        if (e) return false;
        if (static_cast<GLuint>(saved_)!=draw) {
            glBindFramebuffer(0x8ca8 /*READ_FRAMEBUFFER*/,draw);
            if (glGetError()) return false;
            changed_=true;
        }
        return true;
    }
    bool Restore() {
        if (!changed_) return true;
        changed_=false;
        glBindFramebuffer(0x8ca8,static_cast<GLuint>(saved_));
        return glGetError()==GL_NO_ERROR;
    }
    ~ReadFramebufferScope(){Restore();}
};
class TightReadback {
    // Query optional GLES3/extension state individually. An implementation
    // reporting INVALID_ENUM cannot have that state set. Restore only
    // settings we actually modified, including on an early return.
    struct Setting { GLenum pname; GLint normal; GLint saved; bool changed; };
    Setting state_[6] = {
        {GL_PACK_ALIGNMENT, 4, 0, false},
        {0x0d02, 0, 0, false}, // PACK_ROW_LENGTH
        {0x0d03, 0, 0, false}, // PACK_SKIP_ROWS
        {0x0d04, 0, 0, false}, // PACK_SKIP_PIXELS
        {0x93a4, 0, 0, false}, // PACK_REVERSE_ROW_ORDER_ANGLE
        {0x88ed, 0, 0, false}, // PIXEL_PACK_BUFFER_BINDING
    };
    static void Set(const Setting& s, GLint value) {
        if (s.pname == 0x88ed) glBindBuffer(0x88eb, static_cast<GLuint>(value));
        else glPixelStorei(s.pname, value);
    }
public:
    TightReadback() = default;
    TightReadback(const TightReadback&) = delete;
    TightReadback& operator=(const TightReadback&) = delete;
    bool Begin(std::uint32_t& guest_error) {
        // Do not spin on a lost driver context.
        for (unsigned n = 0; ; ++n) {
            const GLenum e = glGetError();
            if (!e) break;
            if (guest_error == 0) guest_error = e;
            if (e == 0x0507 /* CONTEXT_LOST */ || n == 15) return false;
        }
        for (auto& s : state_) {
            glGetIntegerv(s.pname, &s.saved);
            const GLenum e = glGetError();
            if (e == GL_INVALID_ENUM && s.pname != GL_PACK_ALIGNMENT) continue;
            if (e != GL_NO_ERROR) return false;
            if (s.saved != s.normal) {
                Set(s, s.normal);
                if (glGetError() != GL_NO_ERROR) return false;
                s.changed = true;
            }
        }
        return true;
    }
    bool Restore() {
        bool ok = true;
        for (auto& s : state_) {
            if (!s.changed) continue;
            Set(s, s.saved);
            if (glGetError() != GL_NO_ERROR) ok = false;
            s.changed = false;
        }
        return ok;
    }
    ~TightReadback() { Restore(); }
};
} // namespace isomr::gles_detail

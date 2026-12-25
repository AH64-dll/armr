// Test-only owned draw: two scissored solid rows on a real GLES pbuffer.
// The Rust Session owns context creation/rollback/teardown. No game is loaded.
#include <GLES2/gl2.h>
#include <stdio.h>
void fixture_log_driver(void){printf("renderer=%s; GL=%s\n",glGetString(GL_RENDERER),glGetString(GL_VERSION));}
int fixture_alignment(int a){glPixelStorei(GL_PACK_ALIGNMENT,a);return glGetError()==GL_NO_ERROR;}
#include <EGL/egl.h>
static EGLDisplay held_d;
static EGLSurface held_s;
static EGLContext held_c;
int fixture_temporarily_unbind(void){
    held_d=eglGetCurrentDisplay();held_s=eglGetCurrentSurface(EGL_DRAW);held_c=eglGetCurrentContext();
    return eglMakeCurrent(held_d,EGL_NO_SURFACE,EGL_NO_SURFACE,EGL_NO_CONTEXT)==EGL_TRUE;
}
int fixture_rebind(void){return eglMakeCurrent(held_d,held_s,held_s,held_c)==EGL_TRUE;}
// Independent driver-state observations (not pixels or FPS). GLES state is
// allowed to quantize blend color, so compare with an 8-bit tolerance.
static int nearf32(GLfloat x,GLfloat expected){GLfloat d=x-expected;return d>=-0.004f && d<=0.004f;}
int fixture_verify_raster_state(void){
    GLfloat r[4]={0};GLboolean invert=GL_FALSE;GLint n=0;
    glGetFloatv(GL_DEPTH_RANGE,r);if(!nearf32(r[0],0.25f)||!nearf32(r[1],0.75f))return 0;
    glGetFloatv(GL_BLEND_COLOR,r);if(!nearf32(r[0],0.125f)||!nearf32(r[1],0.25f)||!nearf32(r[2],0.5f)||!nearf32(r[3],1.0f))return 0;
    glGetFloatv(GL_SAMPLE_COVERAGE_VALUE,r);glGetBooleanv(GL_SAMPLE_COVERAGE_INVERT,&invert);if(!nearf32(r[0],0.25f)||!invert)return 0;
    glGetIntegerv(GL_FRONT_FACE,&n);if(n!=GL_CW)return 0;
    glGetIntegerv(GL_CULL_FACE_MODE,&n);if(n!=GL_FRONT)return 0;
    glGetIntegerv(GL_DEPTH_FUNC,&n);if(n!=GL_GEQUAL)return 0;
    glGetIntegerv(GL_BLEND_SRC_ALPHA,&n);if(n!=GL_ZERO)return 0;
    glGetIntegerv(GL_BLEND_EQUATION_RGB,&n);if(n!=GL_FUNC_REVERSE_SUBTRACT)return 0;
    glGetIntegerv(GL_STENCIL_REF,&n);if(n!=7)return 0;
    glGetIntegerv(GL_STENCIL_WRITEMASK,&n);if(n!=63)return 0;
    glGetFloatv(GL_POLYGON_OFFSET_FACTOR,r);if(!nearf32(r[0],-0.5f))return 0;
    glGetFloatv(GL_POLYGON_OFFSET_UNITS,r);if(!nearf32(r[0],2.f))return 0;
    return glGetError()==GL_NO_ERROR;
}
#include "../armr_gles_draw.h"
#include <string.h>
int fixture_unpack_bounds(void){
    armr_angle_view_v1 v;if(armr_angle_capture_current(&v)!=ARMR_GFX_OK)return 0;
    const armr_gl_draw_api_v1 *api=armr_gl_get_draw_api_v1();uint32_t val=0,err=0,a[6]={0,0,3,2,8,0};
    uint8_t data[28]={0};GLuint tex=0;glGenTextures(1,&tex);glBindTexture(GL_TEXTURE_2D,tex);
    glPixelStorei(GL_UNPACK_ALIGNMENT,8);
    if(api->execute(&v,27,a,data,27,&val,&err)!=ARMR_GFX_PACK_STATE)return 0;
    if(api->execute(&v,27,a,data,28,&val,&err)!=ARMR_GFX_OK||err)return 0;
    const char *version=(const char*)glGetString(GL_VERSION);
    if(version && strncmp(version,"OpenGL ES 3.",12)==0){
        glPixelStorei(0x0cf3,1);if(api->execute(&v,27,a,data,28,&val,&err)!=ARMR_GFX_PACK_STATE)return 0;
        GLint retained=0;glGetIntegerv(0x0cf3,&retained);if(retained!=1)return 0;glPixelStorei(0x0cf3,0);
        GLuint pbo=0;glGenBuffers(1,&pbo);glBindBuffer(0x88ec,pbo); /* GL_PIXEL_UNPACK_BUFFER */
        if(api->execute(&v,27,a,data,28,&val,&err)!=ARMR_GFX_PACK_STATE)return 0;
        glGetIntegerv(0x88ef,&retained);if((GLuint)retained!=pbo)return 0;
        glBindBuffer(0x88ec,0);glDeleteBuffers(1,&pbo);
    }
    glPixelStorei(GL_UNPACK_ALIGNMENT,4);glDeleteTextures(1,&tex);return glGetError()==GL_NO_ERROR;
}

int fixture_pack_alignment(void){GLint a=0;glGetIntegerv(GL_PACK_ALIGNMENT,&a);return glGetError()==GL_NO_ERROR?a:0;}
// Only offered on actual ES3 contexts. Eagerly verify the invalid state here
// to make a pack-state refusal independent of the implementation under test.
int fixture_pack_rows(GLint n){const char *v=(const char*)glGetString(GL_VERSION);if(!v||strncmp(v,"OpenGL ES 3.",12)!=0)return 0;
    glPixelStorei(0x0d02,n);GLint observed=-1;glGetIntegerv(0x0d02,&observed);return glGetError()==GL_NO_ERROR&&observed==n;}

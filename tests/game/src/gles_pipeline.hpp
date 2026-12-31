#pragma once
#include <EGL/egl.h>
#include <GLES3/gl31.h>
#include <android/log.h>
#include <cstring>
#include <cstdint>

namespace armr_testgame {
template<class T> inline T PipelineProc(const char* name) {
    return reinterpret_cast<T>(eglGetProcAddress(name));
}
inline void CheckProgramPipeline(int width,int height,void(*check)(const char*,bool)) {
    const auto* raw=glGetString(GL_VERSION);
    const char* version=reinterpret_cast<const char*>(raw);
    if(!version||std::strncmp(version,"OpenGL ES ",10)!=0||
       version[10]<'3'||(version[10]=='3'&&version[12]<'1')) {
        __android_log_print(ANDROID_LOG_INFO,"armrtest","ARMR_GLES_PIPELINE unsupported actual profile");
        return;
    }
    auto create=PipelineProc<decltype(&glCreateShaderProgramv)>("glCreateShaderProgramv");
    auto gen=PipelineProc<decltype(&glGenProgramPipelines)>("glGenProgramPipelines");
    auto bind=PipelineProc<decltype(&glBindProgramPipeline)>("glBindProgramPipeline");
    auto stages=PipelineProc<decltype(&glUseProgramStages)>("glUseProgramStages");
    auto active=PipelineProc<decltype(&glActiveShaderProgram)>("glActiveShaderProgram");
    auto validate=PipelineProc<decltype(&glValidateProgramPipeline)>("glValidateProgramPipeline");
    auto info=PipelineProc<decltype(&glGetProgramPipelineiv)>("glGetProgramPipelineiv");
    auto log=PipelineProc<decltype(&glGetProgramPipelineInfoLog)>("glGetProgramPipelineInfoLog");
    auto is=PipelineProc<decltype(&glIsProgramPipeline)>("glIsProgramPipeline");
    auto erase=PipelineProc<decltype(&glDeleteProgramPipelines)>("glDeleteProgramPipelines");
    auto set_matrix=PipelineProc<decltype(&glProgramUniformMatrix2fv)>("glProgramUniformMatrix2fv");
    auto set_color=PipelineProc<decltype(&glProgramUniform4f)>("glProgramUniform4f");
    auto set_vec=PipelineProc<decltype(&glProgramUniform4fv)>("glProgramUniform4fv");
    auto set_uint=PipelineProc<decltype(&glProgramUniform1ui)>("glProgramUniform1ui");
    if(!create||!gen||!bind||!stages||!active||!validate||!info||!log||!is||!erase||
       !set_matrix||!set_color||!set_vec||!set_uint) {
        check("gles31-separable-pipeline",false);return;
    }
    const char* vertex[]={"#version 310 es\n",
        "layout(location=0) in vec2 place; uniform mat2 transform;"
        "void main(){gl_Position=vec4(transform*place,0.0,1.0);}"};
    const char* fragment[]={"#version 310 es\n",
        "precision highp float; precision highp int; layout(location=0) out vec4 color;"
        "uniform vec4 tint; uniform uint selector;"
        "void main(){color=selector==7u?tint:vec4(1.0,0.0,1.0,1.0);}"};
    GLuint vert=create(GL_VERTEX_SHADER,2,vertex),frag=create(GL_FRAGMENT_SHADER,2,fragment);
    GLint linked_v=0,linked_f=0;
    if(vert)glGetProgramiv(vert,GL_LINK_STATUS,&linked_v);
    if(frag)glGetProgramiv(frag,GL_LINK_STATUS,&linked_f);
    if(!vert||!frag||!linked_v||!linked_f){
        check("gles31-separable-shader-link",false);
        if(vert)glDeleteProgram(vert);if(frag)glDeleteProgram(frag);return;
    }
    const GLint matrix=glGetUniformLocation(vert,"transform");
    const GLint color=glGetUniformLocation(frag,"tint");
    const GLint selector=glGetUniformLocation(frag,"selector");
    if(matrix<0||color<0||selector<0){
        check("gles31-separable-uniforms",false);glDeleteProgram(vert);glDeleteProgram(frag);return;
    }
    GLuint pipe=0;gen(1,&pipe);
    const bool generated=pipe!=0;
    glUseProgram(0);bind(pipe);stages(pipe,GL_VERTEX_SHADER_BIT,vert);stages(pipe,GL_FRAGMENT_SHADER_BIT,frag);
    validate(pipe);
    GLint valid=0,v=0,f=0;info(pipe,GL_VALIDATE_STATUS,&valid);info(pipe,GL_VERTEX_SHADER,&v);info(pipe,GL_FRAGMENT_SHADER,&f);
    char message[18]{};message[0]='!';message[17]='?';GLsizei written=-1;
    log(pipe,16,&written,message+1);
    check("gles31-separable-pipeline",
          generated&&is(pipe)&&valid==GL_TRUE&&v==static_cast<GLint>(vert)&&f==static_cast<GLint>(frag)&&
          written>=0&&written<=15&&message[0]=='!'&&message[17]=='?'&&glGetError()==GL_NO_ERROR);

    // Use actual guest VBO and EBO, then draw with no monolithic program.
    // The host must use the real pipeline vertex-stage program for staging.
    const GLfloat triangle[]={-1,-1,3,-1,-1,3};const GLushort indices[]={0,1,2};
    GLuint buffers[2]{};glGenBuffers(2,buffers);
    glBindBuffer(GL_ARRAY_BUFFER,buffers[0]);glBufferData(GL_ARRAY_BUFFER,sizeof(triangle),triangle,GL_STATIC_DRAW);
    glBindBuffer(GL_ELEMENT_ARRAY_BUFFER,buffers[1]);glBufferData(GL_ELEMENT_ARRAY_BUFFER,sizeof(indices),indices,GL_STATIC_DRAW);
    glEnableVertexAttribArray(0);glVertexAttribPointer(0,2,GL_FLOAT,GL_FALSE,0,nullptr);
    glViewport(0,0,width,height);
    const GLfloat identity[]={1,0,0,1};set_matrix(vert,matrix,1,GL_FALSE,identity);
    set_uint(frag,selector,7);set_color(frag,color,0,1,0,1);
    auto draw_pixel=[&](uint8_t r,uint8_t g,uint8_t b){
        glClearColor(0,0,0,1);glClear(GL_COLOR_BUFFER_BIT);
        glDrawElements(GL_TRIANGLES,3,GL_UNSIGNED_SHORT,nullptr);
        uint8_t pixel[4]{};glReadPixels(width/2,height/2,1,1,GL_RGBA,GL_UNSIGNED_BYTE,pixel);
        __android_log_print(ANDROID_LOG_INFO,"armrtest","ARMR_PIPELINE_PIXEL rgba=%u,%u,%u,%u",
            pixel[0],pixel[1],pixel[2],pixel[3]);
        return pixel[0]==r&&pixel[1]==g&&pixel[2]==b&&pixel[3]==255&&glGetError()==GL_NO_ERROR;
    };
    const bool green=draw_pixel(0,255,0);
    const GLfloat red[]={1,0,0,1};set_vec(frag,color,1,red);
    const bool red_pixel=draw_pixel(255,0,0);
    active(pipe,frag);
    const GLfloat blue[]={0,0,1,1};glUniform4fv(color,1,blue);
    const bool blue_pixel=draw_pixel(0,0,255);
    // A negative count must fail without dereferencing the provided address.
    set_vec(frag,color,-1,reinterpret_cast<const GLfloat*>(1));
    const bool bad_count=glGetError()==GL_INVALID_VALUE&&glGetError()==GL_NO_ERROR;
    check("gles31-separable-uniform-pixels",green&&red_pixel&&blue_pixel&&bad_count);
    glDisableVertexAttribArray(0);glBindBuffer(GL_ARRAY_BUFFER,0);glBindBuffer(GL_ELEMENT_ARRAY_BUFFER,0);
    glDeleteBuffers(2,buffers);
    bind(0);erase(1,&pipe);const bool retired=!is(pipe);
    glDeleteProgram(vert);glDeleteProgram(frag);
    check("gles31-separable-retire",retired&&glGetError()==GL_NO_ERROR);
}
} // namespace armr_testgame

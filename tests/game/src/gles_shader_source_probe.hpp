#pragma once
#include <GLES2/gl2.h>
#include <cstring>
#include <array>
#include <algorithm>
namespace armr_testgame {
inline void CheckShaderPieces(void (*check)(const char*, bool)) {
    constexpr char first[] = "precision mediump float;\n";
    constexpr char final[] = "void main(){gl_FragColor=vec4(0.25,0.5,0.75,1.0);}\n";
    const char* const pieces[] = {first, "discarded", "void main(){gl_FragColor=vec4(0.25,0.5,0.75,1.0);}\nnot GLSL"};
    const GLint lengths[] = {-1, 0, static_cast<GLint>(sizeof(final)-1)};
    const GLuint shader = glCreateShader(GL_FRAGMENT_SHADER);
    glShaderSource(shader, 3, pieces, lengths);
    auto exact = [&]() {
        constexpr auto len = sizeof(first) + sizeof(final) - 2;
        char out[256] = {};
        GLint queried = 0; GLsizei count = -1;
        glGetShaderiv(shader, GL_SHADER_SOURCE_LENGTH, &queried);
        glGetShaderSource(shader, sizeof(out), &count, out);
        return count == static_cast<GLsizei>(len) && queried == count + 1 &&
               std::memcmp(out, first, sizeof(first)-1) == 0 &&
               std::memcmp(out + sizeof(first)-1, final, sizeof(final)) == 0;
    };
    check("shader-pieces-exact-source", shader && exact());
    glCompileShader(shader);
    GLint compiled = GL_FALSE;
    glGetShaderiv(shader, GL_COMPILE_STATUS, &compiled);
    check("shader-pieces-driver-compiled", compiled == GL_TRUE && glGetError() == GL_NO_ERROR);
    glShaderSource(shader, -1, nullptr, nullptr);
    const GLenum error = glGetError();
    check("shader-pieces-negative-count-guest-error", error == GL_INVALID_VALUE && glGetError() == GL_NO_ERROR);
    check("shader-pieces-previous-source-retained", exact());
    // Nonzero fill: a missing terminator could otherwise appear to work.
    std::array<char,192> out;out.fill('~');GLsizei used=-3;
    glGetShaderSource(shader,out.size(),&used,out.data());
    check("shader-text-source-terminator-and-tail",used>0&&used+2<static_cast<int>(out.size())&&out[used]==0&&
          std::all_of(out.begin()+used+1,out.end(),[](char v){return v=='~';}));
    out.fill('~');used=-3;glGetShaderSource(shader,4,&used,out.data());
    check("shader-text-truncated-source",used==3&&!std::memcmp(out.data(),"pre\0",4)&&out[4]=='~');
    auto log=[&](GLuint obj,bool program,const char* label) {
        std::array<char,2048> buf;buf.fill('~');GLsizei len=-1;GLint want=0;
        auto get=program?glGetProgramInfoLog:glGetShaderInfoLog;
        if(program)glGetProgramiv(obj,GL_INFO_LOG_LENGTH,&want);else glGetShaderiv(obj,GL_INFO_LOG_LENGTH,&want);
        get(obj,buf.size(),&len,buf.data());
        const bool right=len>=0&&len<static_cast<int>(buf.size())&&buf[len]==0&&
            std::all_of(buf.begin()+len+1,buf.end(),[](char v){return v=='~';})&&
            (want<=1?len==0:len>0);
        // The contents and verbosity of a driver log aren't portable. An
        // available real diagnostic must be truncatable without overwriting read-back storage.
        std::array<char,8> small;small.fill('#');GLsizei n=-3;
        get(obj,3,&n,small.data());
        GLsizei n0=-3;get(obj,0,&n0,small.data()+7);
        check(label,right&&n==std::min<GLsizei>(len,2)&&small[n]==0&&small[n+1]=='#'&&n0==0&&small[7]=='#');
        return len;
    };
    log(shader,false,"shader-text-empty-compiler-log");
    const char* invalid="precision mediump float;\nvoid main(){ bad_symbol_without_declaration; }";
    glShaderSource(shader,1,&invalid,nullptr);glCompileShader(shader);
    glGetShaderiv(shader,GL_COMPILE_STATUS,&compiled);
    check("shader-text-actual-invalid-program-source",compiled==GL_FALSE&&glGetError()==GL_NO_ERROR);
    const GLsizei shader_log=log(shader,false,"shader-text-compiler-diagnostic");
    GLuint program=glCreateProgram();glAttachShader(program,shader);glLinkProgram(program);
    GLint linked=GL_TRUE;glGetProgramiv(program,GL_LINK_STATUS,&linked);
    const GLsizei program_log=log(program,true,"shader-text-linker-diagnostic");
    check("shader-text-actual-link-failed",linked==GL_FALSE&&glGetError()==GL_NO_ERROR);
    if(shader_log>0&&program_log>0) check("shader-text-driver-gave-both-diagnostics",true);
    out.fill('~');used=17;glGetProgramInfoLog(program,-1,&used,out.data());
    check("shader-text-negative-guest-error",glGetError()==GL_INVALID_VALUE&&used==17&&out[0]=='~');
    const char* vs_source="attribute vec2 inputPos; void main(){gl_Position=vec4(inputPos,0.,1.);}";
    GLuint vs=glCreateShader(GL_VERTEX_SHADER),fs=glCreateShader(GL_FRAGMENT_SHADER),ref=glCreateProgram();
    glShaderSource(vs,1,&vs_source,nullptr);glCompileShader(vs);
    const char* fs_source="precision mediump float; void main(){gl_FragColor=vec4(1.);}";
    glShaderSource(fs,1,&fs_source,nullptr);glCompileShader(fs);
    glAttachShader(ref,vs);glAttachShader(ref,fs);glLinkProgram(ref);
    GLint ok=0;glGetProgramiv(ref,GL_LINK_STATUS,&ok);
    std::array<char,48> attr;attr.fill('~');GLsizei al=-9;GLint elems=-9;GLenum type=0;
    glGetActiveAttrib(ref,0,attr.size(),&al,&elems,&type,attr.data());
    check("attribute-reflect-exact-name-and-tail",ok==GL_TRUE && al==8 && elems==1 && type==GL_FLOAT_VEC2 &&
          !std::memcmp(attr.data(),"inputPos",9) && std::all_of(attr.begin()+9,attr.end(),[](char c){return c=='~';}) && glGetError()==GL_NO_ERROR);
    attr.fill('~');al=-1;glGetActiveAttrib(ref,0,4,&al,&elems,&type,attr.data());
    check("attribute-reflect-truncated",al==3&&!std::memcmp(attr.data(),"inp",4)&&attr[4]=='~'&&glGetError()==GL_NO_ERROR);
    al=-2;attr.fill('~');glGetActiveAttrib(ref,0,0,&al,&elems,&type,attr.data());
    check("attribute-reflect-zero-capacity",al==0&&attr.front()=='~'&&elems==1&&type==GL_FLOAT_VEC2&&glGetError()==GL_NO_ERROR);
    al=-3;elems=-3;type=29;attr.fill('~');glGetActiveAttrib(ref,10,6,&al,&elems,&type,attr.data());
    check("attribute-reflect-bad-index-keeps-output",glGetError()==GL_INVALID_VALUE && al==-3&&elems==-3&&type==29&&attr.front()=='~');
    al=-5;glGetActiveAttrib(ref,0,-1,&al,&elems,&type,attr.data());
    check("attribute-reflect-negative-size-keeps-output",glGetError()==GL_INVALID_VALUE && al==-5 && attr.front()=='~');
    GLsizei attached=-1; const GLuint guard=0xa55a5aa5u;
    std::array<GLuint,6> names;names.fill(guard);
    glGetAttachedShaders(ref,6,&attached,names.data());
    check("attached-shaders-pair",attached==2&&((names[0]==vs&&names[1]==fs)||(names[0]==fs&&names[1]==vs))&&names[2]==guard&&glGetError()==GL_NO_ERROR);
    names.fill(guard);glGetAttachedShaders(ref,1,nullptr,names.data());
    check("attached-shaders-single-no-count",(names[0]==vs||names[0]==fs)&&names[1]==guard&&glGetError()==GL_NO_ERROR);
    names.fill(guard);attached=-2;glGetAttachedShaders(ref,0,&attached,names.data());
    check("attached-shaders-zero",attached==0&&names[0]==guard&&glGetError()==GL_NO_ERROR);
    glDeleteShader(vs); // still a live attached name until detach
    glGetAttachedShaders(ref,2,&attached,names.data());
    check("attached-shaders-delete-pending",attached==2&&(names[0]==vs||names[1]==vs)&&glIsShader(vs));
    glDetachShader(ref,vs);names.fill(guard);glGetAttachedShaders(ref,6,&attached,names.data());
    check("attached-shaders-real-detach",attached==1&&names[0]==fs&&names[1]==guard&&glGetError()==GL_NO_ERROR);
    glDetachShader(ref,fs);names.fill(guard);glGetAttachedShaders(ref,6,&attached,names.data());
    check("attached-shaders-empty",attached==0&&names[0]==guard&&glGetError()==GL_NO_ERROR);
    attached=-6;glGetAttachedShaders(ref,-1,&attached,names.data());
    check("attached-shaders-negative-count",attached==-6&&names[0]==guard&&glGetError()==GL_INVALID_VALUE);
    glGetAttachedShaders(fs,1,&attached,names.data());
    check("attached-shaders-wrong-object",attached==-6&&names[0]==guard&&glGetError()==GL_INVALID_OPERATION);
    glDetachShader(ref,fs);check("attached-shaders-not-attached",glGetError()==GL_INVALID_OPERATION);
    glAttachShader(ref,fs);glAttachShader(ref,fs);check("attached-shaders-duplicate-attach",glGetError()==GL_INVALID_OPERATION);
    glDeleteProgram(ref);glDeleteShader(fs);
    glDeleteProgram(program);
    glDeleteShader(shader);
}
}

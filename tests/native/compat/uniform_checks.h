// Exercise both log entry points after a deliberate compile or link failure.
// Compare the truncated prefix without assuming the driver's wording.
static int check_info_log(int program,GLuint id,GLuint wrong){
    GLchar text[16],small[5]={'?','?','?','?','?'};
    GLsizei n=-1;
    if(program)glGetProgramInfoLog(id,sizeof text,&n,text);
    else glGetShaderInfoLog(id,sizeof text,&n,text);
    if(glGetError() || n<3 || n>=16 || text[n])return 0;
    if(program)glGetProgramInfoLog(id,4,0,small);
    else glGetShaderInfoLog(id,4,0,small);
    if(glGetError() || small[3] || small[4]!='?')return 0;
    for(int i=0;i<3;i++)if(small[i]!=text[i])return 0;
    n=-1;
    if(program)glGetProgramInfoLog(id,0,&n,0);
    else glGetShaderInfoLog(id,0,&n,0);
    if(glGetError() || n!=0)return 0;
    small[0]='?';n=-1;
    if(program)glGetProgramInfoLog(wrong,1,&n,small);
    else glGetShaderInfoLog(wrong,1,&n,small);
    if(glGetError()!=GL_INVALID_OPERATION || glGetError() || small[0]!='?' || n!=-1)return 0;
    if(program)glGetProgramInfoLog(id,1,&n,small);
    else glGetShaderInfoLog(id,1,&n,small);
    return !glGetError() && n==0 && !small[0] && small[1]==text[1];
}

// An unsuccessful compile or link is reported by its status, not glGetError.
// Retrying with valid source and a complete program must remain possible.
static int check_program_retry(GLuint program, GLuint vs){
    GLint status=-1;
    if(glCreateShader(0x1234)!=0 || glGetError()!=GL_INVALID_ENUM || glGetError())return 0;
    glDeleteProgram(vs);
    glGetShaderiv(vs,GL_DELETE_STATUS,&status);
    if(status!=GL_FALSE || glGetError()!=GL_INVALID_OPERATION || glGetError())return 0;
    glDeleteShader(program);
    glGetProgramiv(program,GL_DELETE_STATUS,&status);
    if(status!=GL_FALSE || glGetError()!=GL_INVALID_OPERATION || glGetError())return 0;
    glDeleteShader(0x7ffffffe);
    if(glGetError()!=GL_INVALID_VALUE || glGetError())return 0;
    glDeleteProgram(0x7ffffffe);
    if(glGetError()!=GL_INVALID_VALUE || glGetError())return 0;
    glDeleteShader(0);
    glDeleteProgram(0);
    if(glGetError())return 0;
    GLuint scratch=glCreateShader(GL_VERTEX_SHADER);
    const char *source="void main( {";
    glShaderSource(scratch,1,&source,0);
    glCompileShader(scratch);
    glGetShaderiv(scratch,GL_COMPILE_STATUS,&status);
    if(status!=GL_FALSE || glGetError())return 0;
    if(!check_info_log(0,scratch,program))return 0;
    source="void main(){gl_Position=vec4(1.);}";
    glShaderSource(scratch,1,&source,0);
    glCompileShader(scratch);
    glGetShaderiv(scratch,GL_COMPILE_STATUS,&status);
    if(status!=GL_TRUE || glGetError())return 0;
    glShaderSource(scratch,-1,0,0);
    if(glGetError()!=GL_INVALID_VALUE || glGetError())return 0;
    glShaderSource(program,1,&source,0);
    if(glGetError()!=GL_INVALID_OPERATION || glGetError())return 0;
    glShaderSource(scratch,1,(const GLchar *const *)4,0);
    if(glGetError()!=GL_INVALID_VALUE || glGetError())return 0;
    glShaderSource(scratch,1,&source,(const GLint*)4);
    if(glGetError()!=GL_INVALID_VALUE || glGetError())return 0;
    const GLchar *low=(const GLchar*)4;
    glShaderSource(scratch,1,&low,0);
    if(glGetError()!=GL_INVALID_VALUE || glGetError())return 0;
    glShaderSource(scratch,129,0,0);
    if(glGetError()!=GL_OUT_OF_MEMORY || glGetError())return 0;
    // Rejected updates preserve the old source. Zero parts clear it.
    glCompileShader(scratch);
    glGetShaderiv(scratch,GL_COMPILE_STATUS,&status);
    if(status!=GL_TRUE || glGetError())return 0;
    glShaderSource(scratch,0,0,0);
    glCompileShader(scratch);
    glGetShaderiv(scratch,GL_COMPILE_STATUS,&status);
    if(status!=GL_FALSE || glGetError())return 0;
    const GLchar *parts[]={"  /","!",source};
    const GLint sizes[]={2,0,-1};
    glShaderSource(scratch,3,parts,sizes);
    glCompileShader(scratch);
    glGetShaderiv(scratch,GL_COMPILE_STATUS,&status);
    glDeleteShader(scratch);
    if(status!=GL_TRUE || glGetError())return 0;
    glLinkProgram(program);
    glGetProgramiv(program,GL_LINK_STATUS,&status);
    if(status!=GL_FALSE || glGetError())return 0;
    if(!check_info_log(1,program,vs))return 0;
    glUseProgram(program);
    if(glGetError()!=GL_INVALID_OPERATION || glGetError())return 0;
    glCompileShader(program);
    if(glGetError()!=GL_INVALID_OPERATION || glGetError())return 0;
    glLinkProgram(vs);
    if(glGetError()!=GL_INVALID_OPERATION || glGetError())return 0;
    glAttachShader(program,vs);
    if(glGetError())return 0;
    glAttachShader(program,vs);
    return glGetError()==GL_INVALID_OPERATION && !glGetError();
}

// Requires a linked program with an active vec4 uniform. Both desktop paths
// must survive the errors and use the final value on a subsequent draw.
static int check_uniforms(GLuint program, GLint location, const GLfloat value[4]){
    if(location<0 || glGetError())return 0;
    glUseProgram(0);
    glUniform4fv(location,1,value);
    if(glGetError()!=GL_INVALID_OPERATION || glGetError())return 0;
    glUseProgram(program);
    glUniform1i(location,-1);
    if(glGetError()!=GL_INVALID_OPERATION || glGetError())return 0;
    glUniform2fv(location,1,value);
    if(glGetError()!=GL_INVALID_OPERATION || glGetError())return 0;
    glUniform4fv(location,-1,0);
    if(glGetError()!=GL_INVALID_VALUE || glGetError())return 0;
    glUniformMatrix4fv(location,1,GL_TRUE,0);
    if(glGetError()!=GL_INVALID_VALUE || glGetError())return 0;
    glUniform4iv(location,4097,0);
    if(glGetError()!=GL_OUT_OF_MEMORY || glGetError())return 0;
    glUniform4fv(location,1,(const GLfloat*)4);
    if(glGetError()!=GL_INVALID_VALUE || glGetError())return 0;
    glUniform4fv(location,0,0);
    glUniform4fv(-1,1,value);
    glUniform4fv(location,1,value);
    if(glGetError())return 0;
    glUseProgram(0x7ffffffe);
    if(glGetError()!=GL_INVALID_VALUE || glGetError())return 0;
    glUniform4fv(location,1,value);
    return glGetError()==GL_NO_ERROR;
}

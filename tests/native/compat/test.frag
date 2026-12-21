// Original GPU calibration chart. Sample horizontal and vertical gradients,
// hard edges, fine grid lines, concentric circles and polarity markers.
precision mediump float;
varying mediump vec2 uv;
void main() {
    vec2 p=(uv-.5)*vec2(1.777778,1.);
    vec2 grid=abs(fract(p*9.+.5)-.5);
    vec3 ink=vec3(.045,.09,.16);
    vec3 ice=vec3(.78,.96,1.);
    vec3 mint=vec3(.12,.93,.77);
    vec3 orange=vec3(1.,.47,.18);
    vec3 c=ink+vec3(.04,.08,.12)*uv.y;
    c+=vec3(.05,.08,.1)*(1.-step(.022,min(grid.x,grid.y)));
    float r=length(p);
    if(abs(r-.344)<.004 || abs(r-.277)<.002) c=ice;
    if(r<.25) c=mix(mint,vec3(.1,.4,.98),clamp(.5-2.*p.y,0.,1.));
    if(r<.21) c=ink;
    float diamond=abs(p.x)+abs(p.y);
    if(diamond<.162) c=orange;
    if(diamond<.098) c=ink;
    if(diamond<.036) c=ice;
    if(abs(p.x)>.30 && abs(p.x)<.41 && abs(p.y)<.005) c=ice;
    if(abs(p.y)>.30 && abs(p.y)<.39 && abs(p.x)<.005) c=ice;
    if(abs(p.x)>.505 && abs(p.x)<.743 && abs(p.y)<.276) {
        vec2 s=vec2((abs(p.x)-.505)/.238,(p.y+.276)/.552);
        if(p.x<0.) c=mix(ink,ice,floor(s.y*8.)/7.);
        else c=mix(orange,mint,s.y)*(.65+.35*s.x);
        if(fract(s.y*8.)<.052)c=ink;
    }
    if(abs(p.x)>.84 || abs(p.y)>.45)c=ink;
    if(abs(abs(p.x)-.84)<.004 && abs(p.y)<.455)c=mint;
    if(abs(abs(p.y)-.45)<.004 && abs(p.x)<.845)c=mint;
    if(p.y>.406 && p.y<.45 && p.x<-.674 && p.x>-.84)c=orange;
    if(p.y<-.406 && p.y>-.45 && p.x>.674 && p.x<.84)c=mint;
    gl_FragColor=vec4(c,1.);
}

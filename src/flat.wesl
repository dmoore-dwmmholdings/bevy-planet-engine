import bevy_pbr::render::{forward_io::VertexOutput,mesh_view_bindings::view};

struct Climate {
    sky:vec4f,
    climate:vec4f,
    style:vec4f,
    colors:array<vec4f,8>,
}
struct Ocean {
    axes:array<vec4f,64>,
    waves:array<vec4f,64>,
    tide:array<vec4f,3>,
    scale:vec4f,
    wind:vec4f,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> env:Climate;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> light:vec4f;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> clock:vec4f;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var<uniform> weather:vec4f;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var<uniform> sea:Ocean;

fn hash(p:vec2f)->f32 {
    var q=fract(p.xyx*vec3f(0.1031,0.1030,0.0973));
    q+=dot(q,q.yzx+33.33);
    return fract((q.x+q.y)*q.z);
}
fn noise(p:vec2f)->f32 {
    let a=floor(p);
    let t=fract(p);
    let w=t*t*(3.-2.*t);
    return mix(mix(hash(a),hash(a+vec2f(1,0)),w.x),
               mix(hash(a+vec2f(0,1)),hash(a+1.),w.x),w.y);
}
fn fbm(p:vec2f)->f32 {
    var u=p;
    var c=0.;
    var amp=0.51;
    for(var i=0;i<6;i++){
        c+=amp*noise(u);
        u=vec2f(1.65*u.x-1.19*u.y,1.19*u.x+1.65*u.y)+4.72;
        amp*=0.5;
    }
    return c;
}
fn sun_color()->vec3f {
    return mix(vec3f(1.,0.41,0.16),vec3f(1.,0.97,0.85),smoothstep(0.,0.45,light.y));
}
fn day()->f32 {return smoothstep(-0.13,0.14,light.y);}
fn horizon(ray:vec3f)->vec3f {
    let hue=0.29*env.sky.rgb+vec3f(0.42,0.49,0.54);
    let sun=pow(saturate(dot(ray,light.xyz)),4.);
    let glow=sun_color()*sun*(0.32+0.57*exp(-5.*abs(light.y)));
    let dusk=mix(hue,vec3f(0.8,0.32,0.19),0.81*exp(-7.*abs(light.y)));
    return mix(vec3f(0.01,0.021,0.056),dusk+glow,day())*min(1.,env.sky.w);
}

fn cloud_shape(xz:vec2f)->f32 {
    let u=xz*0.00136+clock.y-vec2f(weather.y,weather.x*0.002);
    let cover=fbm(u);
    let clumps=fbm(u*3.7+1.18*cover);
    return (0.64*cover+0.36*clumps)+0.13*(weather.w-1.)+0.06*env.climate.y;
}
fn sky(pos:vec3f,ray:vec3f)->vec3f {
    let air=min(1.,env.sky.w);
    let density=env.sky.w*(0.67+weather.z*0.33);
    let up=saturate(ray.y);
    let toward=saturate(dot(ray,light.xyz));
    let zenith=mix(vec3f(0.0015,0.003,0.014),env.sky.rgb*vec3f(0.18,0.33,0.57),day()*air);
    let blue=1.-exp(-up*4.7/max(0.15,density));
    var c=mix(horizon(ray),zenith,blue);
    let stars=ray.xz*480./max(0.06,up);
    let star=hash(floor(stars));
    c+=(1.-day()*air)*smoothstep(0.992,1.,star)*(1.-smoothstep(0.,0.31,length(fract(stars)-0.5)))*up;
    let sun=6.*smoothstep(0.99983,0.99989,toward)+air*(1.7*pow(toward,400.)+0.54*pow(toward,25.));
    c+=sun_color()*sun*smoothstep(0.,0.023,up);
    if up>0.008 && weather.w*air>0. {
        let path=(680.-pos.y)/up;
        let p=pos.xz+ray.xz*path;
        let body=cloud_shape(p);
        let rim=cloud_shape(p+light.xz*39.);
        let coverage=smoothstep(0.47,0.62,body)*smoothstep(0.012,0.2,up)*air*min(1.,weather.w*2.);
        let lit=saturate(0.84-2.2*(body-0.5)+3.2*(body-rim));
        let shade=mix(vec3f(0.21,0.265,0.36)+0.12*env.sky.rgb,sun_color()*1.23,lit);
        let cloud=mix(vec3f(0.025,0.033,0.057),shade+sun_color()*pow(toward,18.)*lit,day());
        c=mix(c,cloud,coverage);
    }
    return c;
}
fn shadow(pos:vec3f)->f32 {
    if weather.w*env.sky.w<=0. || light.y<=0.0 {return 1.;}
    let point=pos.xz+light.xz*(680.-pos.y)/max(0.035,light.y);
    return 1.-0.53*smoothstep(0.46,0.68,cloud_shape(point))*min(1.,weather.w*env.sky.w);
}
fn ground(pos:vec3f,n:vec3f,moisture:f32,foot:f32)->vec3f {
    // Triplanar coordinates give cliffs the same detail scale as level ground.
    let uv=pos+clock.y;
    let weights=n*n;
    let variation=fbm(pos.xz*0.039+clock.y);
    let stone=dot(weights,vec3f(fbm(uv.yz*0.34),fbm(uv.xz*0.34),fbm(uv.xy*0.34)));
    let detail=1.-smoothstep(0.1,1.65,foot);
    var grit=0.5;
    if detail>0. {
        let micro=uv*4.12;
        let grain=vec3f(fbm(micro.yz),fbm(micro.xz),fbm(micro.xy));
        grit=mix(0.5,dot(weights,grain),detail);
    }
    let wet=moisture+env.climate.y+0.41*(variation-0.5);
    let heat=0.79+env.climate.x-pos.y*0.0075+0.12*(variation-0.5);
    let soil=mix(env.colors[3].rgb,env.colors[4].rgb,smoothstep(0.08,0.5,wet));
    var col=mix(soil,env.colors[5].rgb,smoothstep(0.38,0.72,wet));
    let bank=1.-smoothstep(1.4,7.2,pos.y+2.*(variation-0.5));
    col=mix(col,env.colors[2].rgb,bank);
    let cliff=1.-smoothstep(0.63,0.86,n.y+0.21*(stone-0.5));
    let strata=2.*fbm(vec2f(pos.x+pos.z,pos.y*4.)*0.38+variation*1.7)-1.;
    let rock=env.colors[6].rgb*(0.27+1.18*stone+0.47*strata);
    col=mix(col,rock,cliff);
    let snow=1.-smoothstep(0.05,0.26,heat+0.37*(1.-n.y)+0.14*(stone-0.5));
    col=mix(col,env.colors[7].rgb,snow);
    let rough=env.climate.w;
    let contrast=0.92*(variation-0.5)+0.67*(stone-0.5)+0.85*(grit-0.5);
    col*=max(0.18,1.+rough*contrast);
    let small=vec3f(grit-0.5,0.,stone-0.5);
    let normal=normalize(n+rough*0.37*small);
    let lambert=max(0.,dot(normal,light.xyz));
    let ambient=vec3f(0.24,0.26,0.28)+0.13*env.sky.rgb;
    let direct=1.53*sun_color()*lambert*shadow(pos);
    col*=vec3f(0.009,0.018,0.042)+(ambient+direct)*day();
    col*=0.56+0.44*smoothstep(0.,1.6,pos.y);
    if env.style.x==3. {
        col+=vec3f(1.88,0.23,0.015)*(1.-smoothstep(0.,0.028,abs(stone-0.48)))*smoothstep(0.5,0.7,variation);
    }
    if env.style.x==4. {
        col+=vec3f(0.12,0.96,0.71)*smoothstep(0.56,0.76,stone)*smoothstep(0.5,0.72,variation);
    }
    return col;
}

fn water(pos:vec3f,eye:vec3f,depth:f32,foot:f32)->vec3f {
    var slope=vec2f(0.);
    var crest=0.;
    if sea.wind.w>0. {
        for(var i=0;i<64;i++){
            let axis=sea.axes[i];
            if axis.w*foot>3. {break;}
            let wave=sea.waves[i];
            let dir=normalize(axis.xz);
            let phase=dot(pos.xz,dir)*axis.w+wave.y;
            let amp=(1.-smoothstep(0.8,3.,axis.w*foot))*axis.w*wave.x;
            slope+=dir*amp*cos(phase)*0.76;
            crest+=amp*sin(phase);
        }
    }
    let t=clock.x*min(1.,sea.wind.w*0.1);
    let foam=fbm(pos.xz*0.66-vec2f(t*0.38,t*0.1));
    if env.style.x==3. {
        return mix(env.colors[0].rgb,env.colors[1].rgb,smoothstep(0.27,0.58,foam+crest))*1.72;
    }
    let normal=normalize(vec3f(-slope.x,1.,-slope.y));
    let ray=reflect(-eye,normal);
    let fresnel=0.022+0.73*pow(1.-saturate(dot(normal,eye)),5.);
    let shallow=exp(-depth*0.165);
    var body=mix(env.colors[0].rgb,env.colors[1].rgb,shallow);
    body=mix(body,env.colors[2].rgb*0.78,exp(-depth*1.89));
    let sun=saturate(dot(ray,light.xyz));
    let glint=4.*pow(sun,370.)+0.31*pow(sun,38.);
    let white=smoothstep(0.23,0.41,crest+0.26*(foam-0.5))+(1.-smoothstep(0.,1.45,depth))*foam;
    let shade=shadow(pos);
    let lit=body*(0.018+day()*(0.29+shade*0.77+crest));
    let reflected=sky(pos,vec3f(ray.x,abs(ray.y),ray.z));
    return mix(lit,reflected,fresnel)+day()*shade*(sun_color()*glint+vec3f(0.8,0.92,0.98)*white*min(1.,sea.wind.w*0.12));
}

@fragment
fn fragment(in:VertexOutput)->@location(0) vec4f {
    let pos=in.world_position.xyz;
    let foot=max(length(dpdx(pos)),length(dpdy(pos)));
    let delta=pos-view.world_position;
    let ray=normalize(delta);
    if light.w>2.5 {return vec4f(sky(view.world_position,ray),1.);}
    var col=vec3f(0.);
    if light.w>1.5 {
        let n=normalize(in.world_normal);
        let leaf=env.colors[5].rgb*(0.16+0.61*in.uv.y+0.78*in.uv.x+0.37*noise(pos.xz*3.4+pos.y));
        let snow=select(0.,smoothstep(0.26,0.84,in.uv.x),env.style.x==2.);
        let wood=vec3f(0.089,0.042,0.022);
        let surface=select(mix(leaf,env.colors[7].rgb,snow),wood,in.uv.y<0.);
        col=surface*(0.032+day()*(0.37+1.32*max(0.,dot(n,light.xyz))*sun_color()*shadow(pos)));
    } else if light.w>0.5 {
        col=water(pos,-ray,max(0.,-in.uv.x),foot);
    } else {
        col=ground(pos,normalize(in.world_normal),in.uv.y,foot)*in.uv.x;
    }
    let range=length(delta.xz)/clock.z;
    let haze=env.sky.w*(0.24+0.62*weather.z);
    let fog=1.-exp(-range*range*haze)*(1.-smoothstep(0.64,0.99,range));
    return vec4f(mix(col,horizon(ray),fog),1.);
}

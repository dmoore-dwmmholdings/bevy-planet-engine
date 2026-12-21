import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

struct Climate {
    sky: vec4f,
    climate: vec4f,
    style: vec4f,
    colors: array<vec4f,8>,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> env:Climate;
// elapsed seconds, day fraction, seed, wind speed
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> clock:vec4f;
// cloud time, signed drift, haze, cloud amount
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> weather:vec4f;
// camera center, first column X, spacing
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var<uniform> grid:vec4f;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var<storage,read> columns:array<vec4f>;

fn hash(p:vec2f)->f32 {
    var q=fract(p.xyx*vec3f(0.1031,0.1030,0.0973));
    q+=dot(q,q.yzx+33.33);
    return fract((q.x+q.y)*q.z);
}
fn noise(p:vec2f)->f32 {
    let i=floor(p);
    let t=fract(p);
    let w=t*t*(3.0-2.0*t);
    return mix(mix(hash(i),hash(i+vec2f(1,0)),w.x),
        mix(hash(i+vec2f(0,1)),hash(i+1.0),w.x),w.y);
}
fn fbm(p:vec2f)->f32 {
    var v=p;
    var f=0.0;
    var a=0.51;
    for(var i=0;i<6;i++){
        f+=a*noise(v);
        v=vec2f(1.62*v.x-1.23*v.y,1.23*v.x+1.62*v.y)+7.1;
        a*=0.5;
    }
    return f;
}
fn column(x:f32)->vec3f {
    let u=clamp((x-grid.z)/grid.w,0.0,f32(arrayLength(&columns)-2u));
    let i=u32(floor(u));
    return mix(columns[i].xyz,columns[i+1u].xyz,fract(u));
}

struct Light {
    sun:vec2f,
    day:f32,
    dusk:f32,
    air:vec3f,
    tint:vec3f,
}
fn lighting()->Light {
    let angle=6.2831853*(clock.y-0.25);
    let h=sin(angle);
    let day=smoothstep(-0.14,0.29,h);
    let dusk=exp(-4.1*abs(h-0.09));
    let sun=vec2f(490.*cos(angle),126.+561.*h);
    let hue=env.sky.rgb;
    let pale=vec3f(0.71,0.81,0.83);
    let haze=mix(pale*0.65+hue*0.35,vec3f(1.,0.42,0.21),dusk);
    let air=mix(vec3f(0.039,0.062,0.131),haze,day)*min(1.,env.sky.w);
    let tint=mix(vec3f(0.068,0.12,0.27),mix(vec3f(1.0),vec3f(1.15,0.64,0.37),dusk),day);
    return Light(sun,day,dusk,air,tint);
}
fn sky(p:vec2f,l:Light)->vec3f {
    let air=min(1.,env.sky.w);
    let horizon=exp(-max(0.,p.y-102.)*0.0047/max(0.35,env.sky.w));
    let zenith=mix(vec3f(0.002,0.004,0.021),env.sky.rgb*vec3f(0.2,0.42,0.66),l.day*air);
    var col=mix(zenith,l.air,horizon);
    let cell=floor(p/17.);
    let id=hash(cell+clock.z);
    let dist=length(fract(p/17.)-vec2f(hash(cell),hash(cell+2.)));
    col+=smoothstep(0.85,1.,id)*(1.-smoothstep(0.,0.091,dist))*(1.-l.day*air);
    let d=distance(p,l.sun);
    let sun=mix(vec3f(1.,0.92,0.65),vec3f(1.,0.51,0.15),l.dusk);
    col+=sun*(0.86*exp(-d*0.006)+0.37*exp(-abs(d-44.)*0.063))*l.day*air;
    col=mix(col,vec3f(1.,0.97,0.84),1.-smoothstep(43.,45.,d));
    let moon=vec2f(0.,107.)-l.sun*0.67;
    let phase=smoothstep(31.,32.,distance(p,moon+vec2f(14.,8.)));
    col+=vec3f(0.59,0.79,1.)*(phase*(1.-smoothstep(31.,32.,distance(p,moon)))
        +0.16*exp(-0.016*distance(p,moon)))*(1.-l.day);
    if weather.w*air>0.0 {
        let q=p*vec2f(0.0023,0.0064)+vec2f(clock.z-weather.y*1.8,weather.x*0.004);
        let wisps=fbm(q+0.24*noise(q*3.));
        let cloud=fbm(q*1.65+0.54*wisps);
        let body=0.54*cloud+0.46*wisps+0.13*(weather.w-1.);
        let coverage=smoothstep(0.49,0.64,body)*smoothstep(98.,228.,p.y)*min(1.,weather.w*2.)*air;
        let rim=1.-smoothstep(0.51,0.67,body);
        let shadow=vec3f(0.32,0.38,0.49)+0.28*env.sky.rgb;
        let lit=mix(shadow,vec3f(1.,0.95,0.86),saturate(rim+0.5*cloud));
        col=mix(col,lit*l.tint+0.28*sun*l.day*exp(-0.008*d),0.94*coverage);
    }
    return col;
}

// Distinct depth planes. Shift them with the camera to get parallax.
fn ridge(x:f32,i:f32)->f32 {
    let style=env.style.y;
    let u=vec2f(x*(0.00165+0.00083*i),clock.z+13.1*i+style*1.81);
    let f=fbm(u);
    let serrated=1.-abs(f*2.-1.);
    let mass=0.40+0.64*noise(u*0.83+41.0);
    let peaks=select(serrated*serrated,pow(serrated,4.0),style==4.);
    let valley=1.-0.51*exp(-pow(abs(x-430.)/235.,2.));
    let rugged=select(1.,0.45,env.style.y==1.);
    return 56.-i*39.+(448.-85.*i)*(0.29*f+0.71*peaks)*rugged*mass*valley+72.*(noise(u*0.45)-0.5);
}
fn distance_layer(p:vec2f,l:Light,i:f32,base:vec3f)->vec3f {
    let x=p.x+grid.x*(0.095+0.21*i);
    let h=ridge(x,i);
    let depth=h-p.y;
    let canopy=select(0.,1.,i>1.5 && env.climate.y> -0.26 && env.style.x!=3.);
    let tip=canopy*(4.+19.*hash(vec2f(floor(x/5.),clock.z))*(1.-abs(fract(x/5.)*2.-1.)));
    if depth+tip<0. {return base;}
    // Vary the facet direction as the rock face descends from the crest.
    let coord=vec2f(x,p.y);
    let warp=fbm(coord*0.009+clock.z);
    let strata=vec2f(0.021*(x+0.59*p.y),0.0054*p.y)+1.62*warp;
    let facets=fbm(strata);
    let face=x+min(100.,depth)*(warp-0.23)+9.*facets;
    let slant=(ridge(face-8.,i)-ridge(face+8.,i))*0.051;
    let bright=smoothstep(-0.14,0.27,sign(l.sun.x)*slant+2.1*(facets-0.5));
    let snow=smoothstep(221.,252.,p.y-315.*env.climate.x+107.*(facets-0.5)+64.*(warp-0.5));
    let bare=mix(vec3f(0.03,0.068,0.141),env.colors[6].rgb+vec3f(0.05,0.06,0.1),bright);
    let stone=mix(bare,vec3f(0.23,0.36,0.56)+vec3f(0.79,0.58,0.39)*bright,snow);
    let trees=env.colors[5].rgb*vec3f(0.22,0.37,0.61)+vec3f(0.005,0.018,0.045);
    let surface=mix(stone*(0.67+0.54*warp),trees*(0.35+1.32*facets),canopy);
    let fog=clamp((0.385-0.163*i+0.31*smoothstep(0.,247.,h-p.y+67.*(warp-0.5)))*env.sky.w*sqrt(max(0.1,weather.z)),0.,0.92);
    return mix(surface*l.tint,l.air,fog);
}

fn panorama(pos:vec2f,l:Light)->vec3f {
    let p=pos-grid.xy+vec2f(0.,150.);
    var col=sky(p,l);
    for(var i=0;i<3;i++){col=distance_layer(p,l,f32(i),col);}
    return col;
}

fn flora(p:vec2f,l:Light,base:vec3f)->vec3f {
    if env.style.x==3. || env.style.x==1. {return base;}
    var col=base;
    let fungi=env.style.x==4.;
    let palms=env.style.x==5.;
    for(var k=0;k<2;k++){
        let layer=f32(k);
        let size=47.-layer*21.;
        let cell=floor(p.x/size);
        let seed=vec2f(cell,clock.z+layer*13.);
        let id=hash(seed);
        let x=(cell+0.37+0.26*hash(seed+7.))*size;
        let ground=column(x);
        if ground.x<4. || ground.y<0.22+0.32*id || ground.z<0.08 {continue;}
        let height=size*(0.42+2.23*hash(seed+19.));
        let y=(p.y-ground.x)/height;
        if y< -0.035 || y>1. {continue;}
        let sway=sin(weather.x*1.8+x*0.043)*y*y*min(1.,clock.w*0.1);
        let dx=abs(p.x-x-sway);
        if palms {
            let bend=(id-0.5)*size*0.44;
            let stem=abs(p.x-x-bend*y*y);
            if stem<1.9 && y<0.85 {col=env.colors[6].rgb*l.tint*0.47;}
            let u=abs(p.x-x-bend*0.72-sway)/size;
            let arc=0.83+0.71*u-3.0*u*u;
            let fan=abs(y-arc);
            if u<0.32 && (fan<0.06+0.065*hash(floor(p*0.63)) || abs(y-0.84+u*0.51)<0.06) {
                col=env.colors[5].rgb*l.tint*(1.3+id);
            }
            continue;
        }
        let branch=fract(y*8.+id+noise(p*0.19)*0.34);
        let needles=0.8*noise(p*0.26)+0.2*hash(floor(p));
        var width=(1.-y)*size*(0.10+0.19*(1.-branch)+0.22*needles)+1.1*needles;
        var leaf=env.colors[5].rgb*(0.19+0.53*layer+0.28*id)+vec3f(0.006,0.026,0.04);
        if ground.z<0.32 {leaf+=0.46*env.colors[7].rgb*smoothstep(0.52,0.91,branch);}
        if fungi {
            width=select(0.,size*0.33*sqrt(max(0.,1.-pow(abs(y-0.74)/0.26,2.))),y>0.71);
            leaf=env.colors[4].rgb*(0.45+id);
        }
        if dx<1.8 && y<0.82 {col=vec3f(0.027,0.018,0.028)*l.tint;}
        if y>0.15 && dx<width {
            col=leaf*l.tint*(0.62+0.46*branch);
            if fungi {col+=leaf*(0.53+0.8*needles)*(1.-l.day)+vec3f(0.59,0.12,0.36)*smoothstep(0.69,0.79,needles);}
        }
    }
    return col;
}

fn ground_color(p:vec2f,c:vec3f,l:Light)->vec3f {
    let d=c.x-p.y;
    let q=p+vec2f(clock.z*17.,0.);
    let grain=noise(q*0.64);
    let folds=fbm(q*0.011);
    let stone=fbm(q*vec2f(0.027,0.083)+folds*1.55);
    let cracks=fbm(q*vec2f(0.048,0.019)+folds*1.2);
    let line=fract((q.y+q.x*0.11+74.*folds+10.*stone+35.*cracks)/33.);
    let seam=smoothstep(0.,0.15,line)*(1.-smoothstep(0.84,1.,line));
    let depth=max(0.,d);
    let bed=env.colors[6].rgb;
    let grit=0.37+0.65*stone+0.24*grain;
    let fissure=smoothstep(0.0,0.046,abs(cracks-0.46));
    let strata=bed*grit*(0.16+0.32*seam+0.29*folds)*(0.51+0.49*fissure);
    var col=mix(vec3f(0.005,0.008,0.021),strata,0.77*exp(-depth*0.012));
    let moisture=smoothstep(0.16,0.57,c.y+0.29*(folds-0.5));
    var turf=mix(env.colors[3].rgb,env.colors[4].rgb,moisture);
    turf=mix(turf,env.colors[2].rgb,1.-smoothstep(2.,14.,abs(c.x)));
    turf=mix(turf,env.colors[7].rgb,1.-smoothstep(0.16,0.32,c.z));
    turf=mix(turf,bed*0.49,smoothstep(2.,8.,-c.x));
    let cap=2.5+6.*stone+1.8*grain;
    let soil=mix(bed*0.52,turf,0.32)*grit;
    col=mix(col,soil,1.-smoothstep(cap,cap+11.*folds+5.,depth));
    col=mix(col,turf*grit*(1.26-0.68*depth/cap),1.-smoothstep(cap-1.,cap,depth));
    col*=l.tint;
    if env.style.x==3. {
        col+=vec3f(1.,0.19,0.014)*(1.-smoothstep(0.,0.041,abs(stone-0.46)))*smoothstep(0.48,0.79,folds);
    }
    return col;
}

fn liquid(p:vec2f,c:vec3f,l:Light,wave:f32)->vec3f {
    let depth=wave-p.y;
    let t=clock.x*min(1.5,clock.w*0.1);
    let ripples=fbm(vec2f(p.x*0.023-t*0.28,p.y*0.41+t*0.52));
    let reflected=panorama(vec2f(p.x,-p.y+18.*(ripples-0.5)),l);
    let sun=exp(-abs(p.x-grid.x-l.sun.x+150.*(ripples-0.5))*0.012);
    let bottom=mix(env.colors[1].rgb,env.colors[0].rgb,1.-exp(-0.017*depth));
    let edge=1.-smoothstep(0.,4.,depth);
    if env.style.x==3. {return bottom*(0.53+ripples)+vec3f(0.61,0.27,0.02)*edge;}
    var col=mix(bottom*l.tint,reflected,0.68*exp(-depth*0.033));
    col+=vec3f(1.,0.84,0.52)*sun*l.day*smoothstep(0.55,0.75,ripples)*exp(-depth*0.022);
    col+=l.tint*(edge*0.31+0.15*(1.-smoothstep(0.,6.,p.y-c.x)))*ripples;
    return col;
}

@fragment
fn fragment(in:VertexOutput)->@location(0) vec4f {
    let p=in.world_position.xy;
    let c=column(p.x);
    let l=lighting();
    let wind=min(2.,clock.w*0.1);
    let wave=wind*(1.7*sin(p.x*0.043-clock.x*2.)+0.79*sin(p.x*0.11+clock.x*3.2));
    var col=vec3f(0.);
    if p.y<=c.x {
        col=ground_color(p,c,l);
        if p.y<wave && env.style.x!=3. {
            col=mix(col,env.colors[0].rgb*l.tint*0.46,0.42*exp(-0.05*(c.x-p.y)));
        }
    } else if p.y<wave {
        col=liquid(p,c,l,wave);
    } else {
        col=flora(p,l,panorama(p,l));
        let grass=hash(vec2f(floor(p.x),clock.z))*5.+1.;
        if p.y-c.x<grass && c.x>9. && c.y>0.22 && c.z>0.28 && env.style.x!=3. {
            col=env.colors[4].rgb*l.tint*(0.51+grass*0.13);
        }
    }
    return vec4f(max(col,vec3f(0.)),1.);
}

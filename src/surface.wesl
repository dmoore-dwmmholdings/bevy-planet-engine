import bevy_pbr::render::{mesh_view_bindings::view,mesh_functions,view_transformations::position_world_to_clip};
@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{VertexOutput,Vertex,decompress_vertex};
@if(!PREPASS_PIPELINE)
import bevy_pbr::render::forward_io::{VertexOutput,Vertex,decompress_vertex};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> center_radius: vec4f;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> sun_layer: vec4f;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> weather: vec4f;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var rock: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var rock_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var<uniform> inverse_rotation: vec4f;
struct Climate {
    sky: vec4f,
    climate: vec4f,
    style: vec4f,
    colors: array<vec4f,8>,
    cursor: vec2f,
    light_radii: vec2f,
    brightness: f32,
    prop: vec4f,
    canopy_axes: array<vec4f,2>,
    water_focus: vec4f,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var<uniform> env: Climate;

@group(constants::MATERIAL_BIND_GROUP) @binding(11) var<storage,read> marks: array<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(14) var<storage,read> treads: array<f32>;

fn painted_crowns(p:vec3f)->f32 {
    let x=env.canopy_axes[0];
    let y=env.canopy_axes[1];
    if x.w<=0.0 || dot(cross(x.xyz,y.xyz),p)<=0.0 {return 1.0;}
    let uv=vec2f(dot(x.xyz,p),dot(y.xyz,p))+0.5;
    if any(uv<vec2f(0.0)) || any(uv>=vec2f(1.0)) {return 1.0;}
    let pixel=vec2u(uv*x.w);
    return 1.0-marks[pixel.y*u32(x.w)+pixel.x];
}

// Binding 11 may also have a canopy prefix. See deformation::table.
fn mark_xyz(i:u32)->vec3f {
    return vec3f(marks[i],marks[i+1u],marks[i+2u]);
}
fn mark_bucket(p:vec3f,scale:f32,mask:u32)->u32 {
    let k=vec3u(floor(p*scale)+32768.);
    return ((k.x*73856093u)^(k.y*19349663u)^(k.z*83492791u))&mask;
}
fn tread_xyz(i:u32)->vec3f {
    return vec3f(treads[i],treads[i+1u],treads[i+2u]);
}
fn tread_range(p:vec3f)->vec2u {
    let base=u32(treads[0]);
    if base==0u || any(p<tread_xyz(base+1u)) || any(p>tread_xyz(base+4u)) {return vec2u(0u);}
    let i=base+7u+mark_bucket(p,treads[1],u32(treads[base]));
    return vec2u(u32(treads[i]),u32(treads[i+1u]));
}
fn mark_range(p:vec3f)->vec2u {
    let base=u32(marks[u32(env.style.w)-1u]);
    if base==0u || any(p<mark_xyz(base+1u)) || any(p>mark_xyz(base+4u)) {return vec2u(0u);}
    let i=base+7u+mark_bucket(p,marks[u32(env.style.w)],u32(marks[base]));
    return vec2u(u32(marks[i]),u32(marks[i+1u]));
}

// Radial offset applied after the LOD morph. Match Impact::offset.
fn excavation(p:vec3f)->f32 {
    let span=mark_range(p);
    var displacement=0.;
    for(var j=span.x;j<span.y;j++){
        let i=u32(marks[j]);
        let r=distance(p,mark_xyz(i))/marks[i+3u];
        let bowl=max(0.,1.-r*r);
        displacement+=marks[i+4u]*(0.19*(1.-smoothstep(1.,1.6,r))-1.19*bowl*bowl);
    }
    return clamp(displacement,-0.008,0.008);
}

struct Imprint {
    slope:vec3f,
    tint:f32,
}
fn imprint(p:vec3f, pixel:f32)->Imprint {
    var result:Imprint;
    result.tint=1.;
    if env.style.w==0. || env.prop.w>0. {return result;}
    let hits=mark_range(p);
    for(var j=hits.x;j<hits.y;j++){
        let i=u32(marks[j]);
        let radius=marks[i+3u];
        // At this footprint the visibility weight below is exactly zero.
        if pixel>=radius {continue;}
        let delta=(p-mark_xyz(i))/radius;
        let r=length(delta);
        if r>=1.6 {continue;}
        let outward=delta/max(r,0.0001);
        let grit=0.54*noise(delta*55.)+0.46*noise(delta*137.)-0.5;
        let clod=noise(delta*9.)-0.5;
        let ray=0.66*noise(outward*28.)+0.34*noise(outward*77.);
        let d=r+0.14*clod+0.12*grit+0.08*(ray-0.5);
        let visible=1.-smoothstep(0.25,1.,pixel/radius);
        let depth=marks[i+4u]/radius;
        let t=saturate((r-1.)/0.6);
        let grade=4.76*r*max(0.,1.-r*r)-1.9*t*(1.-t);
        let slope=grade*select(depth,0.32,depth==0.)+clod*0.24+grit*0.48;
        result.slope+=outward*slope*visible*(1.-smoothstep(1.1,1.6,r));
        let rim=1.-smoothstep(0.,0.17,abs(d-1.));
        let ash=1.-smoothstep(0.43,1.07,d);
        let spray=1.-smoothstep(0.92,1.14+0.42*ray,d);
        let streak=(ray-0.5)*smoothstep(0.65,1.12,d);
        let tone=1.-0.56*ash+0.56*rim+spray*(0.58*grit+0.27*clod+1.65*streak-0.20);
        result.tint=min(2.,result.tint*mix(1.,clamp(tone,0.11,1.7),visible));
    }
    // A swept capsule per belt. Use the strongest contribution at joints
    // to avoid dark seams and carry the tread phase across the join.
    let tracks=tread_range(p);
    var best=0.;
    var rut=vec3f(0.);
    var shade=1.;
    for(var j=tracks.x;j<tracks.y;j++){
        let i=u32(treads[j]);
        let width=treads[i+3u];
        if pixel>=width {continue;}
        let a=tread_xyz(i);
        let line=tread_xyz(i+4u)-a;
        let len=length(line);
        let along=line/len;
        let v=p-a;
        let s=clamp(dot(v,along),0.,len);
        let rel=(v-along*s)/width;
        let lateral=length(rel);
        if lateral>0.8 {continue;}
        let grain=noise(p*94900.)-0.5;
        let d=lateral+0.065*grain;
        let fade=treads[i+8u]*(1.-smoothstep(0.32,1.,pixel/width));
        let weight=fade*(1.-smoothstep(0.48,0.77,d));
        if weight*(1.-0.5*lateral)<=best {continue;}
        best=weight*(1.-0.5*lateral);
        let phase=((treads[i+7u]+s)/width-0.38*lateral)*11.42397;
        let tread=(1.-smoothstep(0.08,0.31,pixel/width))*(1.-smoothstep(0.38,0.5,d));
        let print=smoothstep(-0.2,0.5,cos(phase))*tread;
        let edge=1.-smoothstep(0.,0.11,abs(d-0.51));
        let groove=1.-smoothstep(0.37,0.52,d);
        let wall=0.63*edge-0.34*smoothstep(0.51,0.62,d);
        rut=weight*(rel/max(lateral,0.001)*wall+along*0.46*tread*sin(phase));
        shade=mix(1.,1.+0.30*edge-0.50*groove-0.25*print+0.18*grain,weight);
    }
    result.tint=max(0.075,result.tint)*shade;
    result.slope+=rut;
    return result;
}

struct Sea {
    axes: array<vec4f,64>,
    waves: array<vec4f,64>,
    tide: array<vec4f,3>,
    scale: vec4f,
    wind: vec4f,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(10) var<uniform> sea: Sea;

// Keep a minimum band for shoreline detail and widen it for large waves and tides.
fn shore_limit() -> f32 {
    return max(0.002,sea.tide[0].w/max(sea.scale.x,1.));
}

fn tide_m(p:vec3f)->f32 {
    let tensor_p=vec3f(dot(sea.tide[0].xyz,p),dot(sea.tide[1].xyz,p),dot(sea.tide[2].xyz,p));
    return dot(tensor_p,p);
}

struct Swell {
    slope: vec3f,
    height: f32,
    compression: f32,
    unresolved: f32,
}

// The pixel footprint stretches along the sight line near the horizon.
// Project it onto each wave direction, preserving cross-view detail.
fn swell(p:vec3f, footprint:f32, sight:vec3f)->Swell {
    var result:Swell;
    if sea.wind.w==0.0 {return result;}
    for(var i=0;i<64;i++){
        let a=sea.axes[i];
        let span=a.w*footprint;
        let w=sea.waves[i];
        if span>=3.1 {
            result.unresolved+=w.w;
            break;
        }
        let d=clamp(dot(a.xyz,p),-1.0,1.0);
        let tangent=(a.xyz-p*d)*inverseSqrt(max(0.000001,1.0-d*d));
        let stretch=dot(sight,tangent);
        let weight=1.0-smoothstep(0.8,3.1,span*sqrt(1.0+stretch*stretch));
        let phase=asin(d)*sea.scale.x*a.w+w.y;
        let height=sin(phase)*weight*w.x;
        result.height+=height;
        result.slope+=tangent*(a.w*cos(phase)*weight*w.x);
        result.compression+=a.w*height;
        result.unresolved+=0.5*(1.0-weight*weight)*(w.x*a.w)*(w.x*a.w);
    }
    result.unresolved=sqrt(result.unresolved);
    return result;
}

@if(!AIR_PASS)
@vertex
fn vertex(input:Vertex)->VertexOutput {
    var out:VertexOutput;
    let v=decompress_vertex(input,input.instance_index);
    let model=mesh_functions::get_world_from_local(input.instance_index);
    var pos=v.position;
    var normal=vec3f(0.0,1.0,0.0);
    @if(!PREPASS_PIPELINE || VERTEX_NORMALS)
    normal=v.normal;
    @if(VERTEX_UVS_A) {
        out.uv=v.uv;
        if env.prop.w==0.0 {
            @if(VERTEX_COLORS && VERTEX_UVS_B) {
                if v.color.x>0.0 {
                    let eye=local_dir(view.world_position-center_radius.xyz)/center_radius.w;
                    let dir=normalize(pos);
                    let delta=dir-normalize(eye);
                    let altitude=max(0.001,length(eye)-length(pos))*0.52;
                    let d=sqrt(dot(delta,delta)+altitude*altitude);
                    let collapse=smoothstep(0.52,0.80,d/abs(v.color.y));
                    pos=mix(pos,dir*v.color.x,collapse);
                    out.uv=mix(v.uv,v.uv_b,collapse);
                    let xy=v.color.zw;
                    let nz=sign(v.color.y)*sqrt(max(0.0,1.0-dot(xy,xy)));
                    normal=mix(normal,vec3f(xy,nz),collapse);
                }
            }
            // UV1 without morph data identifies the dedicated river mesh.
            var ribbon=false;
            @if(VERTEX_UVS_B && !VERTEX_COLORS) {
                out.uv_b=v.uv_b;
                ribbon=true;
                let eye=local_dir(view.world_position-center_radius.xyz)/center_radius.w;
                let dir=normalize(pos);
                let dist=distance(eye,pos);
                let delta=dir-normalize(eye);
                let altitude=max(0.001,length(eye)-length(pos))*0.52;
                let d=sqrt(dot(delta,delta)+altitude*altitude);
                // A second camera or a pending teleport can see the base
                // shell outside the currently published refinement.
                let coverage=length(vec4f(dir-env.water_focus.xyz,env.water_focus.w));
                let coarse=smoothstep(0.52,0.80,max(d,coverage)/max(env.style.z,0.000001));
                // At the edge of a refinement ring a terrain triangle can
                // span both banks of a narrow tributary. Allow for the
                // unresolved bank slope, fading to zero on the projected mesh.
                out.uv.y=abs(v.uv.y);
                let unresolved=max(0.0,d*0.019-out.uv.y);
                let bridge=min(0.000045,unresolved*0.42)*(1.0-coarse);
                let bias=0.000001+min(0.00004,dist*0.00045)+select(0.0,bridge,v.uv.y>0.0 && v.uv_b.y>0.0 && v.uv_b.x>0.0);
                // Keep the pool above its submerged river. Sink the plume
                // gradually into ocean waves, retaining coverage on coarse land.
                let still=v.uv_b.y==0.0;
                let plume=max(0.0,-v.uv_b.x);
                let sink=plume*plume*0.000012;
                let fine=length(pos);
                let base=select(length(normal),max(fine,length(normal)),still);
                pos=dir*(mix(fine,base,coarse)+bias+select(0.0,0.000012,still)-sink);
            }
            if !ribbon && env.style.w>0. && sun_layer.w<1.5 {
                let dir=normalize(pos);
                let shift=excavation(dir);
                if sun_layer.w<0.5 {
                    pos+=dir*(max(0.,out.uv.x+shift)-max(0.,out.uv.x));
                } else {
                    pos+=dir*shift;
                }
                out.uv.x+=shift;
            }
            if !ribbon && sun_layer.w<0.5 && out.uv.x<shore_limit() && env.style.x!=3.0 {
                let p=normalize(pos);
                let base=mesh_functions::mesh_position_local_to_world(model,vec4f(pos,1.0));
                let dist=distance(view.world_position,base.xyz)/center_radius.w;
                let waves=swell(p,dist*sea.scale.x*0.006,vec3f(0.0));
                let level=(tide_m(p)+waves.height)/sea.scale.x;
                pos+=p*(max(out.uv.x,level)-max(0.0,out.uv.x));
            }
        }
    }
    out.world_position=mesh_functions::mesh_position_local_to_world(model,vec4f(pos,1.0));
    out.position=position_world_to_clip(out.world_position.xyz);
    @if(!PREPASS_PIPELINE || NORMAL_PREPASS_OR_DEFERRED_PREPASS)
    out.world_normal=mesh_functions::mesh_normal_local_to_world(normal,input.instance_index);
    @if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS)
    out.previous_world_position=mesh_functions::mesh_position_local_to_world(
        mesh_functions::get_previous_world_from_local(input.instance_index),vec4f(pos,1.0));
    @if(PREPASS_PIPELINE && UNCLIPPED_DEPTH_ORTHO_EMULATION) {
        out.unclipped_depth=out.position.z;
        out.position.z=min(out.position.z,1.0);
    }
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index=input.instance_index;
    return out;
}

fn local_dir(v: vec3f) -> vec3f {
    let q = inverse_rotation;
    return v + 2.0 * cross(q.xyz, cross(q.xyz,v) + q.w*v);
}

fn hash(p: vec3f) -> f32 {
    var q = fract(p * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn noise(p: vec3f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let w = f*f*(3.0-2.0*f);
    let a = mix(hash(i), hash(i+vec3f(1,0,0)), w.x);
    let b = mix(hash(i+vec3f(0,1,0)), hash(i+vec3f(1,1,0)), w.x);
    let c = mix(hash(i+vec3f(0,0,1)), hash(i+vec3f(1,0,1)), w.x);
    let d = mix(hash(i+vec3f(0,1,1)), hash(i+vec3f(1,1,1)), w.x);
    return mix(mix(a,b,w.y), mix(c,d,w.y), w.z);
}

fn fractal(p: vec3f) -> f32 {
    var q = p;
    var v = 0.0;
    var amp = 0.5;
    for (var i=0; i<7; i++) {
        v += noise(q)*amp;
        q = q.yzx*2.09 + vec3f(1.6,3.5,7.1);
        amp *= 0.51;
    }
    return v;
}

fn stars(ray: vec3f, scale: f32) -> vec3f {
    let p = ray*scale;
    let id = floor(p);
    let rand = hash(id);
    let size = 0.085 + 0.09*hash(id+17.0);
    let intensity = (1.0-smoothstep(0.0,size,length(fract(p)-0.5)))*step(0.88,rand);
    let tint = mix(vec3f(0.52,0.69,1.0),vec3f(1.0,0.83,0.68),hash(id+6.0));
    return tint*intensity*(0.22+3.5*pow(hash(id-34.0),8.0));
}

fn sky(ray: vec3f) -> vec3f {
    let dust = fractal(ray*5.0);
    let band = exp(-9.0*abs(dot(ray,normalize(vec3f(-0.32,1.0,0.07)))+0.13*dust));
    return vec3f(0.001,0.002,0.005)+vec3f(0.016,0.023,0.05)*band*dust*dust
         + stars(ray,127.0) + 0.42*stars(ray,310.0);
}

// Reorient tangent slopes into each projection plane. Project the
// combined gradient onto the surface tangent plane before perturbation.
fn detail(p: vec3f, n: vec3f) -> vec4f {
    var weights = n*n;
    weights *= weights;
    weights /= dot(weights,vec3f(1.0));
    let a = textureSampleLevel(rock,rock_sampler,p.zy,0.0).rgb*2.0-1.0;
    let b = textureSampleLevel(rock,rock_sampler,p.xz,0.0).rgb*2.0-1.0;
    let c = textureSampleLevel(rock,rock_sampler,p.xy,0.0).rgb*2.0-1.0;
    let g = vec3f(0.0,a.y,a.x)*weights.x + vec3f(b.x,0.0,b.y)*weights.y + vec3f(c.xy,0.0)*weights.z;
    return vec4f(g-n*dot(g,n),dot(weights,vec3f(a.z,b.z,c.z)));
}

struct Forecast {
    systems: array<vec4f,4>,
    state: vec4f,
    layers: vec4f,
    air: vec4f,
    decks: vec4f,
    tops: vec2f,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var volume: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var volume_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(9) var<uniform> forecast: Forecast;

fn field(uvw:vec3f) -> vec4f {
    return textureSampleLevel(volume,volume_sampler,uvw,0.0);
}

// Match WeatherFrame::sample. Twist the cloud coordinates around the
// strongest nearby pressure system, with opposite spin in each hemisphere.
fn storm_field(p:vec3f) -> vec4f {
    // Reject all four systems with one cap test. Unit vectors with
    // chord < .39 have dot > .92395. Leave room for roundoff.
    let a=forecast.systems[0];
    let b=forecast.systems[1];
    let c=forecast.systems[2];
    let d=forecast.systems[3];
    let caps=vec4f(dot(a.xyz,p),dot(b.xyz,p),dot(c.xyz,p),dot(d.xyz,p));
    let inside=caps>=vec4f(0.9239);
    if !any(inside) {return vec4f(p,0.);}
    // Usually just one cap covers the sample. Evaluate its true chord
    // length even at the eye, where 1 - dot would lose precision.
    var peak=vec4f(0.);
    var strength=0.;
    if dot(vec4f(1.),select(vec4f(0.),vec4f(1.),inside))==1. {
        let system=select(select(d,c,inside.z),select(b,a,inside.x),any(inside.xy));
        let r=distance(system.xyz,p);
        peak=vec4f(system.xyz,r);
        strength=system.w*((1.-smoothstep(0.065,0.39,r))*smoothstep(0.013,0.054,r));
    } else {
        for(var k=0;k<4;k++) {
            let system=forecast.systems[k];
            let r=distance(system.xyz,p);
            let weight=system.w*((1.-smoothstep(0.065,0.39,r))*smoothstep(0.013,0.054,r));
            if weight>strength {
                peak=vec4f(system.xyz,r);
                strength=weight;
            }
        }
    }
    if strength<=0. {return vec4f(p,0.);}
    let axis=peak.xyz;
    let theta=sign(axis.y)*strength*(1.0-smoothstep(0.015,0.39,peak.w))*2.7;
    let center=dot(axis,p)*axis;
    return vec4f(center+(p-center)*cos(theta)+cross(axis,p)*sin(theta),strength);
}

@group(constants::MATERIAL_BIND_GROUP) @binding(12) var relief:texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(13) var relief_sampler:sampler;

fn mountain_height(p:vec3f)->f32 {
    var uv=p.xy/dot(abs(p),vec3f(1.));
    if p.z<0. {
        let signs=select(vec2f(-1.),vec2f(1.),uv>=vec2f(0.));
        uv=(1.-abs(uv.yx))*signs;
    }
    return (1.-textureSampleLevel(relief,relief_sampler,0.5+0.5*uv,0.).r)*0.085;
}

fn advect(p:vec3f,angle:f32)->vec3f {
    let c=cos(angle);
    let s=sin(angle);
    return vec3f(c*p.x-s*p.z,p.y,s*p.x+c*p.z);
}

// Thin ice filaments, stretched along the zonal wind. The longitude-free
// coordinates stay continuous over the poles and at the date line.
fn cirrus(p:vec3f,h:f32,seed:vec3f)->f32 {
    let jet=forecast.state.y*2.08;
    let wind=advect(p,jet+0.13*sin(5.*p.y+0.43*jet));
    let front=field(wind*1.27+seed.zxy+forecast.state.x*0.002);
    let mid=0.0605+0.004*(front.r-0.5);
    let coverage=smoothstep(0.46,0.76,front.g+0.19*(forecast.state.w-1.));
    if abs(h-mid)>=0.004 || coverage==0. {return 0.;}
    let u=wind*vec3f(1.6,13.2,1.6)+seed+front.rgb*0.67;
    let streak=field(u+vec3f(0.,h*37.,0.));
    let veil=field(u*2.21+0.21*streak.gbr);
    let filament=0.48*streak.r+0.34*veil.g+0.18*streak.a;
    let line=smoothstep(0.33,0.68,filament);
    return 42.*coverage*line*(1.-smoothstep(0.0005,0.004,abs(h-mid)));
}

// A broken field of middle-level cloudlets with its own advected coverage.
fn altocumulus(p:vec3f,h:f32,seed:vec3f)->f32 {
    let wind=advect(p,forecast.state.y*1.44+0.066*cos(p.y*12.));
    let mass=field(wind*1.23+seed.yzx+forecast.state.x*0.0017);
    let height=(h-0.043-0.002*mass.g)/0.008;
    if height<=0. || height>=1. {return 0.;}
    let q=wind*8.1+mass.rgb*0.59+seed.zxy;
    let cells=field(q+vec3f(0.,-h*4.1,0.));
    let small=field(q*2.55+cells.rgb*0.12);
    let body=0.5*mass.r+0.12*cells.r+0.20*cells.a+0.18*small.b;
    let envelope=smoothstep(0.,0.23,height)*(1.-smoothstep(0.28,1.,height));
    return 151.*envelope*smoothstep(0.50,0.63,body+0.19*(forecast.state.w-1.)+0.044*env.climate.y);
}

fn low_cloud(p:vec3f,h:f32,storm:f32,rain:f32,fine:bool,close:f32)->vec2f {
    let climate=forecast.state;
    // A secondary light ray only reads extinction. Rain shafts below
    // the lowest possible base never cast shadows in this model.
    let floor_h=forecast.layers.w*forecast.air.w-0.0015*rain;
    if (!fine && h<floor_h) || h>min(forecast.tops.y*forecast.air.w,forecast.tops.x*forecast.air.w+0.017*rain) {
        return vec2f(0.);
    }
    let drift=climate.y;
    let jet=drift+0.065*sin(8.0*p.y+drift*1.7)+0.012*sin(22.0*p.y-drift*2.5)+h*0.38;
    let wind=advect(p,jet);
    let seed=fract(weather.z*vec3f(0.713,0.527,0.239));
    let circulation=field(wind*0.89+seed+climate.x*0.0014);
    let curl=wind+0.077*(circulation.rgb-0.5);
    let macro_cloud=field(curl*1.56+seed);
    let lift=saturate(circulation.g*0.82+0.52*storm+env.climate.x*0.12);
    // Stable air spreads into shallow sheets. Warm, unstable regions
    // form rounded cumulus. Only the storm cores rise through the gap.
    let convection=smoothstep(0.36,0.66,macro_cloud.r+env.climate.x*0.18+storm*0.53);
    let base=forecast.layers.w*forecast.air.w+0.003*macro_cloud.g-0.0015*rain;
    if h<base && (!fine || rain==0.) {return vec2f(0.);}
    let billow=field(curl*6.1+seed+0.021*drift);
    let top=min(forecast.tops.y*forecast.air.w,min(forecast.tops.x*forecast.air.w,base+0.006+0.009*lift*convection+0.006*(billow.b-0.32))+0.017*rain);
    if h>top {return vec2f(0.0);}
    let height=(h-base)/(top-base);
    let humidity=0.055*env.climate.y+0.32*(climate.w-1.0);
    let coverage=0.61*circulation.r+0.39*macro_cloud.g+humidity+0.23*storm;
    let shape=field(curl*4.85+seed+vec3f((h-0.03)*4.3,-h*5.6,climate.x*0.005));
    let shaft=rain*smoothstep(0.31,0.73,shape.r+0.22*macro_cloud.b)*(1.0-smoothstep(0.0,0.22,height));
    if height<0.0 {return vec2f(0.0,shaft*38.0);}
    let envelope=smoothstep(0.0,0.16,height)*(1.0-smoothstep(0.33,1.0,height));
    let body=coverage+mix(0.10,0.32,convection)*(shape.r-0.5)+0.18*(shape.b-0.5)+0.08*(macro_cloud.a-0.5);
    var density=body-0.562-0.13*(1.0-envelope);
    if fine && density > -0.08 {
        let small=field(curl*14.0+seed+vec3f(drift*0.32,-h*12.0,0.0));
        density+=0.10*(small.b-0.5)+0.065*(small.a-0.5)+0.055*(small.g-0.5);
        let wisps=field(curl*49.0+seed+vec3f(0.0,-h*35.0,drift*0.64));
        density+=0.065*(wisps.b+wisps.r-1.0);
        if close>0.0 {
            // Resolve the edge in 3D when flying through a cloud bank.
            let uv=wind*(1.0+h)+seed;
            let lobes=field(uv*22.0+vec3f(0.0,-climate.x*0.015,0.0));
            let fringe=field(uv*88.0+0.41*lobes.rgb+vec3f(0.0,-climate.x*0.038,0.0));
            density+=close*(0.19*(lobes.b-0.5)+0.12*(lobes.r-0.5)+0.105*(fringe.b+fringe.r-1.0));
        }
    }
    let water=smoothstep(-0.05,0.16,density)*envelope*min(1.0,climate.w*1.6);
    return vec2f(water*(346.0+165.0*storm),shaft*38.0);
}

// X is cloud extinction, Y is precipitation, both per body radius.
// Only precipitation can extend through the clearance above the bed.
fn cloud_density(q:vec3f,fine:bool,close:f32)->vec2f {
    let r=length(q);
    let altitude=r-1.;
    // Sample procedural billows in the original noise coordinates, regardless of shell size.
    let h=altitude*forecast.air.w;
    // Cirrus tops out at .0605 + .002 front offset + .004 half width.
    if altitude<0. || altitude>forecast.decks.w || h>0.06651 {return vec2f(0.);}
    let p=q/r;
    let layers=forecast.layers;
    if !fine && h<layers.w*forecast.air.w-0.0015 {return vec2f(0.);}
    let seed=fract(weather.z*vec3f(0.713,0.527,0.239));
    var water=vec2f(0.);
    if altitude>forecast.decks.z {
        if layers.z>0. {water.x=layers.z*cirrus(p,h,seed);}
    } else {
        if altitude>forecast.decks.x && altitude<forecast.decks.y && layers.y>0. {
            water.x=layers.y*altocumulus(p,h,seed);
        }
        if layers.x>0. && altitude<=forecast.tops.y {
            let system=storm_field(p);
            let rain=smoothstep(0.30,0.89,system.w);
            if rain>0. || (altitude>=layers.w && altitude<forecast.tops.x) {
                water+=layers.x*low_cloud(system.xyz,h,system.w,rain,fine,close);
            }
        }
    }
    if water.x>0. {water.x*=smoothstep(0.004,0.009,(altitude-mountain_height(p))*forecast.air.w);}
    return water*forecast.air.w;
}

// Intersect the sun ray with the dense part of each enabled deck. Uniform
// spacing across the whole sky can put both fast samples in clear air.
fn deck_depth(q:vec3f, sun:vec3f, path:f32, band:vec2f)->f32 {
    let b=dot(q,sun);
    let radii=1.0+band;
    let t=clamp(sqrt(max(vec2f(0.),radii*radii+(b*b-dot(q,q))))-b,vec2f(0.),vec2f(path));
    if t.y<=t.x {return 0.;}
    return cloud_density(q+sun*(0.5*(t.x+t.y)),false,0.).x*(t.y-t.x);
}

// Sample along the actual light path so cloud shadows separate from
// the cloud layer near the terminator.
fn cloud_light(q:vec3f, surface:bool) -> f32 {
    let sun=sun_layer.xyz;
    let b=dot(q,sun);
    let top=1.+forecast.decks.w;
    // Intersect the light ray with both cloud boundaries. At grazing
    // angles the path can be many times the radial layer thickness.
    let r2=dot(q,q);
    let path=sqrt(max(0.,b*b+(top*top-r2)))-b;
    let base=1.+forecast.layers.w-0.0015*forecast.air.z;
    var start=0.;
    if r2<base*base {
        start=sqrt(max(0.,b*b+(base*base-r2)))-b;
    }
    var depth=0.0;
    if start>=path {return 1.;}
    if surface && weather.y==2.0 {
        let scale=forecast.air.z;
        // Match the centers of the low billows, altocumulus and cirrus
        // envelopes in cloud_density. Clip each interval to the visible ray.
        if forecast.layers.x>0. {
            depth+=deck_depth(q,sun,path,forecast.layers.w+vec2f(0.,0.010)*scale);
        }
        if forecast.layers.y>0. {
            depth+=deck_depth(q,sun,path,forecast.decks.x+vec2f(0.,0.008)*scale);
        }
        if forecast.layers.z>0. {
            depth+=deck_depth(q,sun,path,forecast.decks.z+vec2f(0.0015,0.0075)*scale);
        }
        return 0.32+0.68*exp(-depth);
    }
    let taps=6;
    for(var j=0;j<taps;j++){
        let u=f32(j)/f32(taps);
        let v=(f32(j)+1.)/f32(taps);
        let a=select(u*u,u,surface);
        let z=select(v*v,v,surface);
        let h=start+(path-start)*0.5*(a+z);
        let segment=(path-start)*(z-a);
        depth+=cloud_density(q+h*sun,false,0.0).x*segment;
    }
    if surface {return 0.32+0.68*exp(-depth);}
    // A broad secondary lobe approximates light leaking through dense clouds.
    return 0.78*exp(-0.94*depth)+0.22*exp(-0.18*depth);
}

fn close_detail(p: vec3f, n: vec3f, range: f32) -> vec4f {
    var v = vec4f(0.0);
    if range < 0.6 {
        v += (1.0-smoothstep(0.08,0.6,range))*detail(p*17.0,n);
    }
    if range < 0.13 {
        v += (1.0-smoothstep(0.01,0.13,range))*0.64*detail(p*89.0,n);
    }
    if range < 0.04 {
        v += (1.0-smoothstep(0.006,0.04,range))*0.35*detail(p*323.0,n);
    }
    if range < 0.25 {
        v += (1.0-smoothstep(0.04,0.25,range))*0.66*detail(p*73.0,n);
    }
    if range < 0.105 {
        v += (1.0-smoothstep(0.013,0.105,range))*0.91*detail(p*295.0,n);
    }
    if range < 0.038 {
        v += (1.0-smoothstep(0.005,0.038,range))*0.82*detail(p*1190.0,n);
    }
    if range < 0.014 {
        v += (1.0-smoothstep(0.003,0.014,range))*0.52*detail(p*4750.0,n);
    }
    return v;
}

// Sample strata in displaced coordinates. Along steep walls, layers stay
// aligned with height while fine mottling follows the actual rock face.
fn outcrop(q: vec3f, height: f32, grain: f32) -> f32 {
    let wear = fractal(q*320.0);
    let beds = height*12700.0 + 32.0*noise(q*29.0) + 4.0*wear + 1.8*grain;
    let cracks = 1.0-smoothstep(0.01,0.11,abs(noise(q*850.0+wear)-0.5));
    let strata = sin(beds)+0.47*sin(beds*2.7);
    return clamp(0.48+wear+0.37*grain+0.14*strata-0.32*cracks,0.24,1.8);
}

fn moon_light(p:vec3f,normal:vec3f,eye:vec3f,screen:vec2f,footprint:f32)->vec3f {
    let incidence=max(dot(normal,sun_layer.xyz),0.0);
    let facing=max(dot(normal,eye),0.0);
    let horizon=smoothstep(-0.08,0.09,dot(p,sun_layer.xyz));
    let diffuse=incidence/(0.23+incidence+facing);
    return vec3f(0.024,0.033,0.056)+1.85*diffuse*horizon+cursor_light(screen,footprint,horizon);
}

fn moon(p: vec3f, n: vec3f, eye: vec3f, albedo: f32, range: f32, screen:vec2f, footprint:f32) -> vec3f {
    if env.prop.w>0.0 {return env.prop.rgb*moon_light(p,n,eye,screen,footprint);}
    let zoom=1.0-smoothstep(0.02,0.32,range);
    let fine = detail(p*1.7,n)+0.44*detail(p*6.7,n)+env.climate.w*close_detail(p,n,range);
    let mark=imprint(p,footprint);
    let normal = normalize(n-mark.slope+fine.xyz*(0.19+0.28*zoom));
    var tone = clamp(albedo+fine.w*(0.115+0.16*zoom),0.09,1.0);
    if range<0.32 {
        let dust = granules(p*3300.0+fine.w*0.24);
        tone *= mix(1.0,0.81+0.28*dust,zoom);
    }
    let regolith = mix(vec3f(0.095,0.098,0.109),vec3f(0.84,0.78,0.72),tone*tone);
    return mark.tint*regolith*moon_light(p,normal,eye,screen,footprint);
}

// The surface and the transparent sky shell integrate the same medium
// in local units. Directions point from the camera toward the fragment.
fn air_density(radius: f32) -> vec2f {
    if radius<1. || radius>forecast.air.y {return vec2f(0.);}
    let h = max(0.0,radius-1.0)*forecast.air.w;
    return exp(-h*vec2f(6.0/0.07,295.0))*vec2f(1.0,forecast.state.z)*env.sky.w*forecast.air.w;
}

fn beta_r() -> vec3f {
    // RGB extinction at sea level, with the artist's linear sky color.
    return 0.32 + 9.2*pow(env.sky.rgb,vec3f(1.18));
}

fn sun_transmission(q: vec3f) -> vec3f {
    if forecast.air.x<=0.0 || env.sky.w<=0.0 { return vec3f(1.0); }
    let r2 = dot(q,q);
    let b = dot(q,sun_layer.xyz);
    // Smooth finite solar disc as the ray clears the planet's shadow.
    let lit = smoothstep(-0.014,0.014,b+sqrt(max(0.0,r2-1.0)));
    if lit<=0.0 { return vec3f(0.0); }
    let path = max(0.0,sqrt(max(0.0,b*b+forecast.air.y*forecast.air.y-r2))-b);
    // Quadratic spacing resolves the dense air near the ground.
    // The same five midpoints, independent so the GPU can overlap
    // square roots and exponentials across the optical-depth samples.
    let t=path*vec4f(0.02,0.10,0.26,0.50);
    let r=sqrt(max(vec4f(0.),r2+t*(2.*b+t)));
    let h=max(vec4f(0.),r-1.)*forecast.air.w;
    let w=select(vec4f(0.),vec4f(0.04,0.12,0.20,0.28),(r>=vec4f(1.)) & (r<=vec4f(forecast.air.y)));
    let a=vec2f(dot(w,exp(-h*(6./0.07))),dot(w,exp(-h*295.)));
    let last=path*0.82;
    let od=a*vec2f(1.,forecast.state.z)*env.sky.w*forecast.air.w
        +0.36*air_density(sqrt(max(0.,r2+last*(2.*b+last))));
    return lit*exp(-path*(od.x*beta_r()+od.y*5.0));
}

fn phase_hg(mu: f32, g: f32) -> f32 {
    return (1.0-g*g)*pow(max(0.01,1.0+g*g-2.0*g*mu),-1.5);
}

struct Transport {
    radiance: vec3f,
    transmission: vec3f,
}

fn atmosphere(end: vec3f, eye: vec3f, distance_to_eye: f32, jitter: f32) -> Transport {
    var result=Transport(vec3f(0.0),vec3f(1.0));
    let cloudy=weather.y*forecast.state.w>0.0 && any(forecast.layers.xyz>vec3f(0.));
    if forecast.air.x<=0.0 || (!cloudy && env.sky.w<=0.0) { return result; }
    // Stop at the real displaced surface or far side of the air shell.
    let b=dot(end,eye);
    let r2=dot(end,end);
    let outer=min(distance_to_eye,sqrt(max(0.,b*b+(forecast.air.y*forecast.air.y-r2)))-b);
    // Ocean triangles can chord below sea level. Stop the march where
    // the view ray enters water, keeping all steps in the visible air.
    var inner=0.;
    if r2<1. {
        inner=sqrt(b*b+(1.-r2))-b;
    }
    let span=outer-inner;
    if span<=0. {return result;}
    let start=end+outer*eye;
    let mu=clamp(dot(-eye,sun_layer.xyz),-1.0,1.0);
    let rayleigh=0.75*(1.0+mu*mu);
    let mie=phase_hg(mu,0.76);
    let fast=weather.y==2.0;
    let cloud_steps=select(clamp(20.0+230.0*span*forecast.air.w,24.0,84.0),10.0,fast);
    let steps=select(14.0,cloud_steps,cloudy);
    // Concentrate steps around an observer under the clouds. Finer
    // samples here keep the nearest billows from breaking into screen noise.
    let bias=0.86*(1.0-smoothstep(0.03,0.075,(length(end+eye*distance_to_eye)-1.)*forecast.air.w));
    let step_len=span/steps;
    let scattering=beta_r();
    let phase=0.54+0.21*phase_hg(mu,0.67)+0.25*phase_hg(mu,-0.28);
    for(var i=0; i<i32(ceil(steps)); i++) {
        let u=f32(i)/steps;
        let v=min((f32(i)+1.0)/steps,1.0);
        let along=f32(i)*step_len*(1.0-bias*(1.0-u));
        let width=span*(v-u)*(1.0-bias*(1.0-u-v));
        // Rotate the stratified sample per interval to break up grazing bands.
        let shift=fract(jitter+f32(i)*0.61803399);
        let q=start-eye*(along+width*select(0.5,shift,cloudy));
        let r=length(q);
        let air=air_density(r);
        let molecular=air.x*scattering;
        let aerosol=air.y*5.0;
        var extinction=molecular+aerosol;
        let sunlight=sun_transmission(q);
        var source=(molecular*rayleigh+aerosol*0.84*mie)*sunlight;
        if cloudy && r<1.+forecast.decks.w {
            let close=1.0-smoothstep(0.045,0.28,distance_to_eye-outer+along);
            let water=cloud_density(q,true,close);
            if water.x+water.y>0.0 {
                // Approximate interior darkening from local extinction in fast mode.
                var light=1.0/(1.0+0.002*forecast.air.z*water.x);
                if !fast && any(sunlight>vec3f(0.)) {light=cloud_light(q,false);}
                let day=smoothstep(-0.19,0.43,dot(q,sun_layer.xyz));
                let bounce=(vec3f(0.22)+0.15*env.sky.rgb)*(0.02+day)*(0.38+0.62*smoothstep(0.021,0.048,(r-1.)*forecast.air.w));
                let direct=sunlight*(phase*light*1.42)*(1.0-0.5*close*(1.0-light));
                source+=water.x*(bounce+direct)+water.y*(0.45*bounce+0.29*direct);
                extinction+=water.x+water.y;
            }
        }
        let attenuation=exp(-extinction*width);
        result.radiance+=result.transmission*source*(1.0-attenuation)/max(extinction,vec3f(0.00001));
        result.transmission*=attenuation;
        if max(result.transmission.x,max(result.transmission.y,result.transmission.z))<0.003 {break;}
    }
    return result;
}

// Specular sky and sun. A shell intersection samples the same weather
// field used overhead. Broaden the solar reflection as waves fall below
// a pixel so that glints merge into a continuous path out to the horizon.
fn water_light(p:vec3f,n:vec3f,eye:vec3f,body:vec3f,rough:f32,close:f32)->vec3f {
    let sun=sun_layer.xyz;
    let mu=saturate(dot(n,eye));
    let ray=reflect(-eye,n);
    let up=saturate(dot(ray,p));
    let horizon=exp(-5.0*up);
    var sky_color=mix(0.38*env.sky.rgb,0.42*env.sky.rgb+vec3f(0.29,0.31,0.32),horizon);
    if close>0.0 && weather.y*forecast.state.w>0.0 && up>0.0 {
        let bands=vec3f(forecast.layers.w+0.0047*forecast.air.z,0.047*forecast.air.z,0.061*forecast.air.z);
        var optical=0.;
        for(var i=0;i<3;i++){
            let radius=1.+bands[i];
            let t=sqrt(up*up+radius*radius-1.)-up;
            optical+=cloud_density(p+t*ray,false,0.0).x*0.005*forecast.air.z;
        }
        let cover=close*smoothstep(0.0,0.2,up)*(1.0-exp(-optical));
        sky_color=mix(sky_color,vec3f(0.69,0.73,0.76),cover);
    }
    let fresnel=0.0204+0.9796*pow(1.0-mu,5.0);
    // A normalized glossy lobe, with a softer halo from small ripples.
    let off_axis=1.0-saturate(dot(ray,sun));
    let width=rough*rough;
    let spark=0.008*exp(-off_axis/width)/width+0.16*exp(-16.0*off_axis);
    let sun_color=vec3f(1.0,0.92,0.78)*spark*(0.7+3.1*fresnel);
    let day=smoothstep(-0.05,0.09,dot(p,sun));
    return mix(body,sky_color*select(0.,min(1.0,env.sky.w),forecast.air.x>0.)*day,0.84*fresnel)+sun_color*day;
}

fn ocean_color(p:vec3f,eye:vec3f,waves:Swell,depth:f32,pixel:f32,range:f32)->vec3f {
    let sun=sun_layer.xyz;
    let day=saturate(dot(p,sun));
    let near=1.0-smoothstep(0.04,0.30,range);
    let wind=sea.wind.w;
    let active_sea=smoothstep(0.0,7.0,wind);
    let meters=p*sea.scale.x;
    let drift=sea.wind.xyz*(weather.x*wind);
    let grazing=saturate(abs(dot(p,eye)));
    let projected=pixel/max(0.055,grazing);
    let chop=active_sea*(1.0-smoothstep(2.0,21.0,sqrt(projected*pixel)));
    var surface_slope=waves.slope;
    var foam=0.0;
    var glimmer=0.0;
    if chop>0.0 {
        // Warp two different ripple scales by a slower, traveling gust
        // field. These are body-local positions, continuous over the poles.
        let gust=field((meters-drift*0.47)*0.00048);
        let wake=field((meters-drift*0.24)*0.0102+0.37*gust.rgb);
        let spray=field((meters.zxy-drift.zxy*0.13)*0.037+0.24*wake.gbr);
        let fine=1.0-smoothstep(0.65,3.6,pixel);
        let ripple=(wake.rgb-0.5)+fine*(spray.gbr-0.5);
        let strength=0.14+0.31*gust.r;
        surface_slope+=chop*strength*(ripple-p*dot(p,ripple));
        glimmer=chop*(gust.g-0.5);
        // Wind foam forms where short waves crowd together, independent
        // of the absolute height of a passing long swell.
        let froth=0.56*wake.g+0.44*mix(0.5,spray.r,fine);
        let breaking=waves.compression+0.32*(froth-0.5)+0.15*(gust.r-0.5);
        let caps=smoothstep(0.30,0.51,breaking)*smoothstep(4.0,19.0,wind);
        let surf_width=(2.0+0.48*wind)*(0.44+1.02*gust.g+0.30*(wake.r-0.5));
        let wash=1.0-smoothstep(0.0,surf_width*1.5,depth);
        let lace=smoothstep(0.25,0.65,froth+0.52*waves.compression);
        let breaker=exp(-abs(depth-surf_width+1.7*(froth-0.5))*0.64);
        let surf=wash*(0.12+0.69*lace*lace)+0.59*lace*breaker;
        foam=chop*saturate(surf+caps*(0.42+0.66*lace));
    }
    // At grazing angles a pixel covers many crests. Limit the variance of
    // the reflected horizon as their projected spacing collapses.
    let visibility=mix(1.0,0.14,smoothstep(7.0,68.0,projected));
    let normal=normalize(p-surface_slope*visibility);
    let rough=0.024+0.030*active_sea+mix(0.125,waves.unresolved,visibility)*active_sea;
    // Light returning from the bottom vanishes first in the red channel.
    // Broad submerged banks and fine sand modulate the bottom, not the sky.
    var body=env.colors[0].rgb*0.75;
    if depth<650.0 {
        let bank=field(p*38.7);
        let reef=field(p.zxy*185.3+0.79*bank.rgb);
        let bed=mix(0.57,1.29,smoothstep(0.25,0.75,0.61*bank.g+0.39*reef.r));
        let path=depth*(1.0+0.24*(1.0-abs(dot(p,eye))));
        let shelf=exp(-path*0.012);
        let trans=exp(-path*vec3f(0.13,0.045,0.031));
        body=mix(body,env.colors[1].rgb*bed,shelf);
        body=mix(body,env.colors[2].rgb*bed*0.81,trans);
    }
    let direct=saturate(dot(normal,sun));
    let scatter=max(0.0,waves.compression)*day*(0.23+0.77*saturate(dot(sun,-eye)));
    let underwater=body*(0.012+0.75*day+0.56*direct+0.25*glimmer*day)
        +env.colors[1].rgb*scatter*0.76;
    let water=water_light(p,normal,eye,underwater,rough,near);
    let bubbles=vec3f(0.82,0.94,0.99)*(0.01+0.55*day+0.78*direct);
    return mix(water,bubbles,foam);
}

// Each edge carries its signed distance from the centerline, half width,
// time remaining to the outlet per unit radius and current speed.
fn river(p:vec3f,eye:vec3f,pixel_width:f32,tangent:vec3f,bank:vec2f,flow:vec2f,screen:vec2f)->vec3f {
    let pixel=max(0.000002,pixel_width);
    let half_width=max(bank.y,0.000001);
    let inland=smoothstep(0.0,3.5*half_width,flow.x*flow.y);
    let lateral=bank.x*sea.scale.x;
    let arrival=flow.x*sea.scale.x;
    let velocity=flow.y;
    let nl=dot(p,sun_layer.xyz);
    let day=smoothstep(-0.09,0.08,nl);
    let light=max(0.0,nl)*day+cursor_light(screen,pixel,day);
    if velocity==0.0 {
        // Wind ripples are fixed in planet space. Shore shallows follow
        // the measured rim rather than the direction of the inflow.
        let shelf=(1.0-bank.x)*bank.y*sea.scale.x+flow.x*110.0;
        let grain=noise(p*sea.scale.x*0.018);
        let stones=noise(p*sea.scale.x*0.095);
        let wind=field(p*sea.scale.x*0.0016+vec3f(weather.x*0.0012));
        let ripple=0.065*(1.0-smoothstep(2.0,12.0,pixel*sea.scale.x));
        let normal=normalize(p+ripple*(wind.xyz-0.5));
        let shallows=mix(env.colors[2].rgb,env.colors[1].rgb,0.32+0.54*stones);
        let water=mix(env.colors[0].rgb,env.colors[1].rgb,0.13+0.36*grain);
        let tint=mix(shallows,water,smoothstep(0.0,95.0,shelf+39.0*(grain-0.5)));
        let reflection=water_light(p,normal,eye,tint*(0.04+light)*(0.63+0.39*stones),0.08,1.0);
        return surface_tint(reflection,p,nl,day);
    }
    let scour=field(p*1138.0);
    let center_weight=saturate(1.0-abs(bank.x)/half_width);
    let detail_fade=1.0-smoothstep(3.0,17.0,pixel*sea.scale.x);
    let bed=field(p*sea.scale.x*0.0041);
    let gravel=noise(p*sea.scale.x*0.15);
    let rock=0.64*bed.g+0.36*gravel;
    // Arrival time is continuous across changes in speed. Offsetting it
    // by the clock advects eddies downstream, while bank detail stays fixed.
    let current=vec3f((arrival+weather.x)*0.13,lateral*0.115,bed.r*2.4+0.49*scour.g);
    let eddy=noise(current+2.0*bed.g);
    let riffle=noise(current.yzx*2.81+1.4*eddy);
    let rough=0.10+0.68*smoothstep(0.8,3.8,velocity);
    let across=cross(p,tangent);
    let normal=normalize(p+detail_fade*rough*((eddy-0.5)*tangent+(riffle-0.5)*across));
    let shallows=mix(env.colors[2].rgb*0.42,env.colors[1].rgb*0.57,rock);
    let pool=mix(env.colors[0].rgb,env.colors[1].rgb,0.17+0.17*bed.r);
    let deep=smoothstep(0.0,0.73,center_weight+0.19*(bed.g-0.5));
    let diffuse=mix(light,saturate(dot(normal,sun_layer.xyz)),0.62);
    let body=mix(shallows,pool,deep)*(0.04+diffuse)*(0.54+0.88*rock);

    let reflection=water_light(p,normal,eye,body,0.084+0.11*rough,detail_fade);
    let white=smoothstep(0.62,0.91,0.54*eddy+0.46*riffle);
    // The bake reserves values above four for whitewater. Long
    // streaks follow travel time over the lip and break up downstream.
    let rapid=smoothstep(4.0,4.5,velocity);
    let face=smoothstep(4.65,6.0,velocity);
    var foam=rough*white*detail_fade*smoothstep(0.27,0.72,rock);
    if rapid>0.0 {
        let threads=noise(vec3f(lateral*0.34,arrival*0.025+weather.x*0.45,eddy));
        let froth=smoothstep(0.33,0.78,0.48*riffle+0.52*threads);
        let lace=smoothstep(0.37,0.69,threads+0.24*(eddy-0.5));
        let spray=smoothstep(0.34,0.74,0.65*riffle+0.35*gravel);
        let curtain=mix(0.30,0.09+0.41*lace+0.17*spray,detail_fade);
        foam+=rapid*(0.08+0.52*mix(0.44,froth,detail_fade))+face*curtain;
    }
    let glimmer=reflection*(1.0+detail_fade*0.38*(eddy-0.5))+vec3f(0.83,0.91,0.95)*foam*light;
    // Leave a broken line of gravel at the bank and lighten the plume
    // where the last few channel widths meet coastal water.
    let reach=(0.07+0.28*scour.r+0.20*(gravel-0.5))*(1.0-0.75*face);
    let gravel_edge=1.0-smoothstep(reach-0.08,reach+0.06,center_weight);

    let stones=mix(env.colors[6].rgb,env.colors[2].rgb,gravel*0.7);
    let plume=mix(env.colors[1].rgb,env.colors[2].rgb,0.45+0.33*bed.g);
    let tide_edge=0.24*(bed.r-0.5)+0.13*(gravel-0.5);
    let estuary=mix(plume*0.72,env.colors[1].rgb*1.45,smoothstep(-0.16,0.48,tide_edge-flow.x));
    let water=mix(estuary*(0.03+light),glimmer,0.18+0.82*inland);
    var color=mix(water,stones*(0.03+light)*(0.22+rock*0.53),gravel_edge*inland);
    color*=mix(vec3f(1.0),sun_transmission(p),day);
    if weather.y*forecast.state.w>0.0 && nl>0.0 {
        color*=cloud_light(p,true);
    }
    return color;
}

fn cursor_light(pixel:vec2f, footprint:f32, day:f32)->f32 {
    if env.brightness<=0.0 || day>=1.0 {return 0.0;}
    // Compare in output pixels. The main pass may be smaller than the
    // viewport, while both origins stay in physical target coordinates.
    let scale=view.viewport.zw/view.main_pass_viewport.zw;
    let delta=(pixel-view.main_pass_viewport.xy)*scale-(env.cursor-view.viewport.xy);
    let radius=min(env.light_radii.x*view.viewport.w,env.light_radii.y*scale.y/max(1e-9,footprint));
    let fade=smoothstep(0.55,1.0,length(delta)/radius);
    return env.brightness*(1.0-fade)*(1.0-day);
}

fn land_light(p:vec3f,normal:vec3f,zoom:f32,day:f32,torch:f32)->vec3f {
    let sun=sun_layer.xyz;
    let nl=dot(p,sun);
    var light = (max(0.0,dot(normal,sun))+0.10*zoom*max(0.0,nl))*day;
    if torch>0.0 {
        let side=normalize(cross(p,select(vec3f(0.,1.,0.),vec3f(1.,0.,0.),abs(p.y)>0.99)));
        light+=torch*max(0.0,dot(normal,normalize(p+0.8*side)));
    }

    return vec3f(0.008,0.014,0.028)+1.44*light;
}

fn surface_tint(albedo:vec3f,q:vec3f,nl:f32,day:f32)->vec3f {
    var color=albedo;
    color*=mix(vec3f(1.0),sun_transmission(q),day);
    if weather.y*forecast.state.w>0.0 && nl>0.0 && length(q)<1.+forecast.decks.w {
        color*=cloud_light(q,true);
    }
    return color;
}

fn planet(p: vec3f, n: vec3f, eye: vec3f, data: vec2f, range: f32, angular_pixel:f32, screen:vec2f) -> vec3f {
    let sun = sun_layer.xyz;
    let q = p*(1.0+max(0.0,data.x));
    let zoom=1.0-smoothstep(0.03,0.36,range);
    if env.prop.w>0.0 {
        let nl=dot(p,sun);
        let day=smoothstep(-0.09,0.08,nl);
        let torch=cursor_light(screen,range*angular_pixel,day);
        let lit=land_light(p,n,zoom,day,torch);
        return surface_tint(env.prop.rgb*lit,p*(1.0+data.x),nl,day);
    }
    let fine = detail(p*1.1,n)+0.45*detail(p*4.8,n)+env.climate.w*close_detail(q,n,range);
    let slope = 1.0-clamp(dot(n,p),0.0,1.0);
    var waves:Swell;
    var level=0.0;
    let pixel=range*sea.scale.x*angular_pixel;
    if data.x<shore_limit() && env.style.x!=3.0 {
        waves=swell(p,pixel,eye/max(0.04,abs(dot(p,eye))));
        level=(tide_m(p)+waves.height)/sea.scale.x;
    }
    let elevation=data.x-level+fine.w*mix(0.00085,0.000012,1.0-(1.0-zoom)*(1.0-zoom));
    let region = fractal(p*18.0 + weather.z)-0.5;
    let wet = data.y + fine.w*0.14 + region*0.38 + env.climate.y;
    let latitude = abs(p.y) + fine.w*0.035;
    let heat = 0.86-latitude*latitude+env.climate.x+region*0.24;
    let edge=mix(0.00012,0.000012,zoom);
    let land=smoothstep(-edge,edge,elevation);
    let polar = 1.0-smoothstep(-0.05,0.08,heat);
    let cold = heat-elevation*42.0+0.46*slope;
    let snow = 1.0-smoothstep(-0.08,0.19,cold);
    let mark=imprint(p,range*angular_pixel);
    let normal=normalize(mix(p-waves.slope,n-mark.slope+(0.29+0.27*zoom)*fine.xyz,land));
    let nl = dot(p,sun);
    let day = smoothstep(-0.09,0.08,nl);
    let torch=cursor_light(screen,range*angular_pixel,day);
    let lighting=land_light(p,normal,zoom,day,torch);

    let arid = env.colors[3].rgb;
    let grass = env.colors[4].rgb;
    let forest = env.colors[5].rgb;
    let moisture = wet-0.24*exp(-80.0*(latitude-0.37)*(latitude-0.37));
    var soil = mix(arid,grass,smoothstep(0.04,0.4,moisture));
    let canopy = smoothstep(0.36,0.68,moisture)*smoothstep(0.14,0.35,cold);
    soil = mix(soil,forest,canopy);
    let tundra = 1.0-smoothstep(0.14,0.36,cold);
    soil = mix(soil,mix(arid,env.colors[7].rgb,0.23),tundra*0.75);
    soil = mix(soil,env.colors[2].rgb,1.0-smoothstep(0.0,0.00085,elevation));
    let cliff = smoothstep(0.006,0.016,elevation+slope*0.045);
    soil = mix(soil,env.colors[6].rgb,cliff);
    soil = mix(soil,env.colors[7].rgb,snow);
    soil *= max(0.2,1.0+fine.w*0.46);
    var veins = 0.0;
    if range<0.36 && land>0.0 {
        let grain = noise(q*2740.0+weather.z)-0.5;
        let stone = outcrop(q,data.x,grain);
        let crowns = granules(q*1540.0+grain*0.41);
        let trees = (0.46+0.81*crowns+0.32*grain)*mix(0.7,1.24,noise(q*432.0));
        let rock = max(cliff,smoothstep(0.012,0.12,slope));
        let painted=canopy*painted_crowns(p);
        var local = mix(1.0+grain*0.62,trees,painted);
        local = mix(local,stone,rock);
        let fissure = 1.0-smoothstep(0.0,0.21,granules(q*210.0+fine.w*0.13));
        let frost = (1.0-fissure*0.42+grain*0.31);
        local = mix(local,frost,snow*(1.0-0.65*rock));
        if env.style.y==1.0 {
            let ripple = sin(dot(q,vec3f(12300.0,4290.0,5060.0))+noise(q*630.0)*5.0);
            local = mix(local,1.0+ripple*0.21+grain*0.4,1.0-rock);
        }
        if env.style.x==3.0 {veins=fissure*smoothstep(0.44,0.69,noise(q*187.0))*zoom;}
        if env.style.x==4.0 {veins=pow(crowns,4.0)*smoothstep(0.65,0.92,noise(q*1300.0))*painted*zoom;}
        soil*=max(0.18,mix(1.0,local,zoom*env.climate.w));
    }

    let shelf = exp(min(0.0,elevation)*690.0);
    var color=soil*lighting;
    if env.style.x==3.0 {
        color=mix(mix(env.colors[0].rgb,env.colors[1].rgb,shelf)*lighting,color,land);
    } else if polar<1.0 {
        let depth=-elevation*sea.scale.x;
        let damp=1.0-smoothstep(0.0,3.0+0.22*sea.wind.w,-depth);
        color*=1.0-0.42*zoom*damp;
        if land<1.0 {
            let lit_sea=mix(env.colors[0].rgb,env.colors[1].rgb,0.7*shelf)*torch;
            color=mix(ocean_color(p,eye,waves,max(0.0,depth),pixel,range)+lit_sea,color,land);
        }
    }
    color=mix(color,env.colors[7].rgb*lighting,polar)*mix(1.,mark.tint,land);
    color=surface_tint(color,q,nl,day);
    // Molten channels and bioluminescent forest margins remain visible at night.
    if env.style.x==3.0 {
        let crust = smoothstep(-0.22,0.21,region+fine.w*0.32);
        color += vec3f(2.1,0.26,0.018)*(1.0-land)*(0.22+1.2*crust+shelf);
        color += vec3f(2.75,0.24,0.01)*veins;
    }
    if env.style.x==4.0 {
        color += vec3f(0.22,0.93,0.82)*smoothstep(0.18,0.44,region+fine.w*0.17)*canopy*land*(1.0-day*0.88);
        color += vec3f(0.025,1.35,0.85)*veins;
    }
    return color;
}

// A bounded jittered lattice approximation to Worley's F2 - F1.
// Narrow gaps between nearest neighbours are the cool intergranular lanes.
fn granules(pos: vec3f) -> f32 {
    var first = 8.0;
    var second = 8.0;
    for (var z = -1; z <= 1; z++) {
        for (var y = -1; y <= 1; y++) {
            for (var x = -1; x <= 1; x++) {
                let cell = floor(pos) + vec3f(f32(x),f32(y),f32(z));
                let jitter = vec3f(hash(cell),hash(cell+41.0),hash(cell-71.0));
                let delta = cell + 0.14 + 0.72*jitter - pos;
                let d = dot(delta,delta);
                second = min(second,max(first,d));
                first = min(first,d);
            }
        }
    }
    return smoothstep(0.0,0.23,sqrt(second)-sqrt(first));
}

fn stellar_tint() -> vec3f {
    // Artistic HDR palette, keyed by the star's effective temperature.
    let warm = mix(vec3f(1.0,0.105,0.022),vec3f(1.0,0.46,0.105),smoothstep(2600.0,5800.0,weather.w));
    return mix(warm,vec3f(0.38,0.68,1.0),smoothstep(5800.0,11000.0,weather.w));
}

fn photosphere(p: vec3f, eye: vec3f) -> vec3f {
    let t = weather.x * 0.11;
    let q = p*6.0 + weather.z;
    let flow = vec3f(noise(q+t),noise(q.yzx-t),noise(q.zxy+7.0+t));
    let belts = fractal(q*1.45+flow*1.3);
    let turbulence = vec3f(noise(p*95.0+t),noise(p.yzx*110.0-t),noise(p.zxy*118.0+t));
    let cell = granules(88.0*p+flow*2.3+weather.z+0.37*turbulence);
    let hot = fractal(p*42.0 + flow*2.0 + weather.z);
    let spots = smoothstep(0.61,0.74,belts) * (1.0-smoothstep(0.42,0.76,abs(p.y)));
    let activity = clamp(weather.y,0.0,1.0);
    let field = (0.24+cell*0.65+hot*1.28)*(0.52+belts*1.26);
    let mu = clamp(dot(p,eye),0.0,1.0);
    let limb = 1.0-0.47*(1.0-mu)-0.23*(1.0-mu)*(1.0-mu);
    let radiance = field*limb*(1.0-0.97*pow(spots,1.3)*sqrt(activity));
    return stellar_tint()*radiance*1.56 + vec3f(1.0,0.72,0.38)*pow(radiance,3.0)*0.12;
}

fn corona(offset: vec3f, eye: vec3f) -> vec4f {
    let nearest = offset - dot(offset,eye)*eye;
    let r = length(nearest);
    if r < 0.999 || r > 1.54 {return vec4f(0.0);}
    let height = r-1.0;
    let dir = nearest/r;
    let threads = fractal(dir*36.0 + weather.z + weather.x*0.06 - height*3.0);
    let plumes = fractal(dir*9.0 + threads*0.74 + weather.z - weather.x*0.035);
    let intensity = exp(-height*23.0)*0.64 +
        exp(-height*7.0)*smoothstep(0.38,0.81,plumes)*threads*(0.7+weather.y);
    return vec4f(stellar_tint()*2.0,clamp(intensity,0.0,1.0)*(1.0-smoothstep(1.34,1.54,r)));
}

@if(!AIR_PASS && !PREPASS_PIPELINE)
@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4f {
    let pos = in.world_position.xyz;
    let offset = local_dir(pos-center_radius.xyz)/center_radius.w;
    let p = normalize(offset);
    let eye = local_dir(normalize(view.world_position-pos));
    let n = local_dir(normalize(in.world_normal));
    let angular_pixel=max(length(dpdx(eye)),length(dpdy(eye)));
    let layer = sun_layer.w;
    if layer>4.5 {return corona(offset,eye);}
    if layer>3.5 {return vec4f(photosphere(p,eye),1.0);}
    if layer>2.5 {return vec4f(sky(-eye),1.0);}
    let jitter=fract(52.982*fract(dot(in.position.xy,vec2f(0.06711056,0.00583715))));
    if layer>1.5 {
        let air=atmosphere(offset,eye,length(view.world_position-pos)/center_radius.w,jitter);
        let tr=air.transmission;
        let opacity=clamp(1.0-min(tr.x,min(tr.y,tr.z)),0.0,1.0);
        // AlphaMode::Blend expects straight color.
        return vec4f(air.radiance/max(0.00001,opacity),opacity);
    }
    let range = length(view.world_position-pos)/center_radius.w;
    if layer>0.5 {return vec4f(moon(p,n,eye,in.uv.y,range,in.position.xy,range*angular_pixel),1.0);}
    // Mode 3 writes zero alpha as a coverage tag on opaque ground.
    // The cinematic resolves its air from the displaced surface depth.
    let resolve=weather.y==3.;
    var air=Transport(vec3f(0.),vec3f(1.));
    if !resolve {air=atmosphere(offset,eye,range,jitter);}
    @if(VERTEX_UVS_B && !VERTEX_COLORS) {
        if layer<0.5 && env.prop.w==0.0 {
            // Break up the seaward edge of the opaque plume, revealing
            // the underlying wave surface through the last part of the tip.
            if in.uv_b.x< -0.1 {
                let side=abs(in.uv.x)/max(in.uv.y,0.000001);
                let fade=smoothstep(0.24,1.0,-in.uv_b.x+0.14*side);
                if jitter<fade {discard;}
            }
            let water=river(p,eye,range*angular_pixel,n,in.uv,in.uv_b,in.position.xy);
            return vec4f(air.radiance+air.transmission*water,select(1.,0.,resolve));
        }
    }
    let data=select(in.uv,vec2f(length(offset)-1.0,0.0),env.prop.w>0.0);
    let land=planet(p,n,eye,data,range,angular_pixel,in.position.xy);
    return vec4f(air.radiance+air.transmission*land,select(1.,0.,resolve));
}

@if(AIR_PASS) {
@group(0) @binding(1) var scene_color: texture_2d<f32>;
@group(0) @binding(2) var scene_depth: texture_depth_multisampled_2d;

@fragment
fn resolve_air(@builtin(position) position:vec4f, @location(0) uv:vec2f)->@location(0) vec4f {
    let pixel=vec2i(position.xy);
    let scene=textureLoad(scene_color,pixel,0);
    if scene.a>=1. {return scene;}
    let d=vec4f(textureLoad(scene_depth,pixel,0),textureLoad(scene_depth,pixel,1),
                textureLoad(scene_depth,pixel,2),textureLoad(scene_depth,pixel,3));
    // Only average depths on the foreground surface. Partial coverage
    // at the limb also includes clear sky or very distant objects.
    let near=max(max(d.x,d.y),max(d.z,d.w));
    let mask=select(vec4f(0.),vec4f(1.),d>=vec4f(0.9*near));
    let z=dot(d,mask)/dot(mask,vec4f(1.));
    if z<=0. {return scene;}
    // Infinite reverse-Z perspective. Reconstruct in camera-relative
    // coordinates before rotating into the current planet's local frame.
    let ndc=uv*vec2f(2.,-2.)+vec2f(-1.,1.);
    let ray=vec3f(ndc/vec2f(view.clip_from_view[0].x,view.clip_from_view[1].y),-1.);
    let delta=(view.world_from_view*vec4f(ray,0.)).xyz*(view.clip_from_view[3].z/z);
    let offset=local_dir(view.world_position-center_radius.xyz+delta)/center_radius.w;
    let eye=local_dir(normalize(-delta));
    let jitter=fract(52.982*fract(dot(position.xy,vec2f(0.06711056,0.00583715))));
    let air=atmosphere(offset,eye,length(delta)/center_radius.w,jitter);
    return vec4f(mix(air.radiance+air.transmission*scene.rgb,scene.rgb,scene.a),1.);
}
}

import bevy_pbr::render::{forward_io::{VertexOutput,Vertex,decompress_vertex}, mesh_view_bindings::view,mesh_functions,view_transformations::position_world_to_clip};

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
}
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var<uniform> env: Climate;

struct Sea {
    axes: array<vec4f,64>,
    waves: array<vec4f,64>,
    tide: array<vec4f,3>,
    scale: vec4f,
    wind: vec4f,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(10) var<uniform> sea: Sea;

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

@vertex
fn vertex(input:Vertex)->VertexOutput {
    var out:VertexOutput;
    let v=decompress_vertex(input,input.instance_index);
    let model=mesh_functions::get_world_from_local(input.instance_index);
    var pos=v.position;
    @if(VERTEX_UVS_A) {
        out.uv=v.uv;
        if sun_layer.w<0.5 && v.uv.x<0.002 && env.style.x!=3.0 {
            let p=normalize(pos);
            let base=mesh_functions::mesh_position_local_to_world(model,vec4f(pos,1.0));
            let dist=distance(view.world_position,base.xyz)/center_radius.w;
            let waves=swell(p,dist*sea.scale.x*0.006,vec3f(0.0));
            let level=(tide_m(p)+waves.height)/sea.scale.x;
            pos+=p*(max(v.uv.x,level)-max(0.0,v.uv.x));
        }
    }
    out.world_position=mesh_functions::mesh_position_local_to_world(model,vec4f(pos,1.0));
    out.position=position_world_to_clip(out.world_position.xyz);
    out.world_normal=mesh_functions::mesh_normal_local_to_world(v.normal,input.instance_index);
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
    var strength=0.0;
    var warped=p;
    for(var k=0;k<4;k++) {
        let system=forecast.systems[k];
        let axis=system.xyz;
        let d=distance(axis,p);
        let ring=(1.0-smoothstep(0.065,0.39,d))*smoothstep(0.013,0.054,d);
        if system.w*ring>strength {
            strength=system.w*ring;
            let theta=sign(axis.y)*strength*(1.0-smoothstep(0.015,0.39,d))*2.7;
            let center=dot(axis,p)*axis;
            warped=center+(p-center)*cos(theta)+cross(axis,p)*sin(theta);
        }
    }
    return vec4f(warped,strength);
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
    let u=wind*vec3f(1.6,13.2,1.6)+seed+front.rgb*0.67;
    let streak=field(u+vec3f(0.,h*37.,0.));
    let veil=field(u*2.21+0.21*streak.gbr);
    let filament=0.48*streak.r+0.34*veil.g+0.18*streak.a;
    let line=smoothstep(0.33,0.68,filament);
    let coverage=smoothstep(0.46,0.76,front.g+0.19*(forecast.state.w-1.));
    let mid=0.0605+0.004*(front.r-0.5);
    return 42.*coverage*line*(1.-smoothstep(0.0005,0.004,abs(h-mid)));
}

// A broken field of middle-level cloudlets with its own advected coverage.
fn altocumulus(p:vec3f,h:f32,seed:vec3f)->f32 {
    let wind=advect(p,forecast.state.y*1.44+0.066*cos(p.y*12.));
    let mass=field(wind*1.23+seed.yzx+forecast.state.x*0.0017);
    let q=wind*8.1+mass.rgb*0.59+seed.zxy;
    let cells=field(q+vec3f(0.,-h*4.1,0.));
    let small=field(q*2.55+cells.rgb*0.12);
    let body=0.5*mass.r+0.12*cells.r+0.20*cells.a+0.18*small.b;
    let height=(h-0.043-0.002*mass.g)/0.008;
    let envelope=smoothstep(0.,0.23,height)*(1.-smoothstep(0.28,1.,height));
    return 151.*envelope*smoothstep(0.50,0.63,body+0.19*(forecast.state.w-1.)+0.044*env.climate.y);
}

fn low_cloud(p:vec3f,h:f32,storm:f32,rain:f32,fine:bool,close:f32)->vec2f {
    let climate=forecast.state;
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
    let base=forecast.layers.w+0.003*macro_cloud.g-0.0015*rain;
    let billow=field(curl*6.1+seed+0.021*drift);
    let top=min(0.055,min(0.042,base+0.006+0.009*lift*convection+0.006*(billow.b-0.32))+0.017*rain);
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
    let h=r-1.;
    if h<0. || h>0.067 {return vec2f(0.);}
    let p=q/r;
    let layers=forecast.layers;
    let seed=fract(weather.z*vec3f(0.713,0.527,0.239));
    var water=vec2f(0.);
    if h>0.056 {
        if layers.z>0. {water.x=layers.z*cirrus(p,h,seed);}
    } else {
        if h>0.043 && h<0.053 && layers.y>0. {
            water.x=layers.y*altocumulus(p,h,seed);
        }
        if layers.x>0. {
            let system=storm_field(p);
            let rain=smoothstep(0.30,0.89,system.w);
            if rain>0. || (h>=layers.w && h<0.042) {
                water+=layers.x*low_cloud(system.xyz,h,system.w,rain,fine,close);
            }
        }
    }
    if water.x>0. {water.x*=smoothstep(0.004,0.009,h-mountain_height(p));}
    return water;
}

// Sample along the actual light path so cloud shadows separate from
// the cloud layer near the terminator.
fn cloud_light(q:vec3f, surface:bool) -> f32 {
    let sun=sun_layer.xyz;
    let b=dot(q,sun);
    let top=1.067;
    let path=clamp(sqrt(max(0.0,b*b+top*top-dot(q,q)))-b,0.0,0.15);
    var depth=0.0;
    // Sample all altitudes, biasing the shadow taps toward the cloud
    // itself for interior lighting. Avoid wasting ground taps in clear air.
    let gap=max(0.,1.+forecast.layers.w-0.002-length(q));
    let start=min(path,gap/max(0.1,b+0.5*path));
    for(var j=0;j<6;j++){
        let u=f32(j)/6.;
        let v=(f32(j)+1.)/6.;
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
        v += (1.0-smoothstep(0.01,0.13,range))*0.64*detail(p*89.0,n);
        v += (1.0-smoothstep(0.006,0.04,range))*0.35*detail(p*323.0,n);
    }
    if range < 0.25 {
        v += (1.0-smoothstep(0.04,0.25,range))*0.66*detail(p*73.0,n);
        v += (1.0-smoothstep(0.013,0.105,range))*0.91*detail(p*295.0,n);
        v += (1.0-smoothstep(0.005,0.038,range))*0.82*detail(p*1190.0,n);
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

fn moon(p: vec3f, n: vec3f, eye: vec3f, albedo: f32, range: f32) -> vec3f {
    let zoom=1.0-smoothstep(0.02,0.32,range);
    let fine = detail(p*1.7,n)+0.44*detail(p*6.7,n)+env.climate.w*close_detail(p,n,range);
    let normal = normalize(n+fine.xyz*(0.19+0.28*zoom));
    let incidence = max(dot(normal,sun_layer.xyz),0.0);
    let facing = max(dot(normal,eye),0.0);
    let horizon = smoothstep(-0.08,0.09,dot(p,sun_layer.xyz));
    let diffuse = incidence/(0.23+incidence+facing);
    var tone = clamp(albedo+fine.w*(0.115+0.16*zoom),0.09,1.0);
    if range<0.32 {
        let dust = granules(p*3300.0+fine.w*0.24);
        tone *= mix(1.0,0.81+0.28*dust,zoom);
    }
    let regolith = mix(vec3f(0.095,0.098,0.109),vec3f(0.84,0.78,0.72),tone*tone);
    return regolith*(vec3f(0.024,0.033,0.056)+1.85*diffuse*horizon);
}

// The surface and the transparent sky shell integrate the same medium
// in local units. Directions point from the camera toward the fragment.
fn air_density(radius: f32) -> vec2f {
    let h = max(0.0,radius-1.0);
    return exp(-h*vec2f(86.0,295.0))*vec2f(1.0,forecast.state.z)*env.sky.w;
}

fn beta_r() -> vec3f {
    // RGB extinction at sea level, with the artist's linear sky color.
    return 0.32 + 9.2*pow(env.sky.rgb,vec3f(1.18));
}

fn sun_transmission(q: vec3f) -> vec3f {
    if env.sky.w<=0.0 { return vec3f(1.0); }
    let r2 = dot(q,q);
    let b = dot(q,sun_layer.xyz);
    // Smooth finite solar disc as the ray clears the planet's shadow.
    let lit = smoothstep(-0.014,0.014,b+sqrt(max(0.0,r2-1.0)));
    if lit<=0.0 { return vec3f(0.0); }
    let path = max(0.0,sqrt(max(0.0,b*b+1.1449-r2))-b);
    // Quadratic spacing resolves the dense air near the ground.
    var od = vec2f(0.0);
    for(var i=0; i<5; i++) {
        let a = f32(i)*0.2;
        let t = path*(a*a+0.2*a+0.02);
        let r = sqrt(max(0.0,r2+t*(2.0*b+t)));
        od += air_density(r)*(0.4*a+0.04);
    }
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
    if !cloudy && env.sky.w<=0.0 { return result; }
    // Stop at the real displaced surface or far side of the air shell.
    let b=dot(end,eye);
    let span=min(distance_to_eye,max(0.0,sqrt(max(0.0,b*b+1.1449-dot(end,end)))-b));
    let start=end+span*eye;
    let mu=clamp(dot(-eye,sun_layer.xyz),-1.0,1.0);
    let rayleigh=0.75*(1.0+mu*mu);
    let mie=phase_hg(mu,0.76);
    let steps=select(14.0,clamp(20.0+230.0*span,24.0,84.0),cloudy);
    // Concentrate steps around an observer under the clouds. Finer
    // samples here keep the nearest billows from breaking into screen noise.
    let bias=0.86*(1.0-smoothstep(1.03,1.075,length(end+eye*distance_to_eye)));
    let step_len=span/steps;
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
        let molecular=air.x*beta_r();
        let aerosol=air.y*5.0;
        var extinction=molecular+aerosol;
        let sunlight=sun_transmission(q);
        var source=(molecular*rayleigh+aerosol*0.84*mie)*sunlight;
        if cloudy && r<1.067 {
            let close=1.0-smoothstep(0.045,0.28,distance_to_eye-span+along);
            let water=cloud_density(q,true,close);
            if water.x+water.y>0.0 {
                let light=cloud_light(q,false);
                let day=smoothstep(-0.19,0.43,dot(q,sun_layer.xyz));
                let bounce=(vec3f(0.22)+0.15*env.sky.rgb)*(0.02+day)*(0.38+0.62*smoothstep(1.021,1.048,r));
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
        let bands=vec3f(forecast.layers.w+0.0047,0.047,0.061);
        var optical=0.;
        for(var i=0;i<3;i++){
            let radius=1.+bands[i];
            let t=sqrt(up*up+radius*radius-1.)-up;
            optical+=cloud_density(p+t*ray,false,0.0).x*0.005;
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
    return mix(body,sky_color*min(1.0,env.sky.w)*day,0.84*fresnel)+sun_color*day;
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

// Packet zero stores grid resolution. Each bin contains a contiguous range
// of (two endpoints with half-widths, speed + travel time) triples.
@group(constants::MATERIAL_BIND_GROUP) @binding(11) var<storage,read> channels:array<vec4f>;

fn stream(p:vec3f,eye:vec3f,range:f32,pixel_width:f32,light:f32,land_color:vec3f)->vec3f {
    if channels[0].x==0.0 || sea.scale.z<=0.0 || range>1.5 {return land_color;}
    let side=u32(channels[0].x);
    let cell=min(vec3u((p+1.0)*(0.5*f32(side))),vec3u(side-1u));
    let bin=channels[1u+cell.x+side*(cell.y+side*cell.z)];
    if bin.x==bin.y {return land_color;}
    let curve=vec3f(noise(p*275.0),noise(p*236.0+2.0),noise(p*200.0+7.0))-0.5;
    let q=normalize(p+curve*0.0015);
    let pixel=max(0.000002,pixel_width);
    let scour=field(p*1138.0);
    let bank=0.56+0.48*noise(p*734.0)+0.31*noise(p*2452.0)+0.16*noise(p*8192.0)
        +0.36*(scour.r-0.5)+0.21*(noise(p*28921.0)-0.5);
    var best=0.005;
    var half_width=0.0;
    var arrival=0.0;
    var velocity=0.0;
    var tangent=vec3f(0.0);
    var lateral=0.0;
    for(var i=u32(bin.x);i<u32(bin.y);i+=3u){
        let a=channels[i];
        let b=channels[i+1u];
        let edge=b.xyz-a.xyz;
        let t=clamp(dot(q-a.xyz,edge)/max(1e-12,dot(edge,edge)),0.0,1.0);
        let center=normalize(a.xyz+edge*t);
        let width=mix(a.w,b.w,t)*bank;
        let d=distance(q,center)-width;
        if d<best {
            best=d;
            half_width=width;
            let flow=channels[i+2u];
            velocity=flow.x;
            arrival=(flow.y+(1.0-t)*length(edge)/velocity)*sea.scale.x;
            tangent=normalize(edge);
            lateral=dot(q-center,cross(center,tangent))*sea.scale.x;
        }
    }
    let margin=min(0.00032,0.65*half_width+0.000038);
    if best>pixel+margin || half_width<=0.000001 {return land_color;}
    let center_weight=saturate(-best/half_width);
    let detail_fade=1.0-smoothstep(3.0,17.0,pixel*sea.scale.x);
    let bed=field(q*sea.scale.x*0.0041);
    let gravel=noise(q*sea.scale.x*0.15);
    let rock=0.64*bed.g+0.36*gravel;
    let edge_cover=1.0-smoothstep(-pixel,margin+pixel,best);
    let sediment=smoothstep(0.25,0.73,0.45*rock+0.55*scour.g);
    let bar=(1.0-smoothstep(0.0,margin*(0.2+0.82*sediment),best))*sediment;
    let stones=mix(env.colors[6].rgb,env.colors[2].rgb,gravel*sediment);
    let bank_color=mix(land_color*(0.25+0.45*rock),stones*(0.03+light),bar);
    let wet=mix(land_color,bank_color,edge_cover);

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
    let foam=rough*white*detail_fade*smoothstep(0.27,0.72,rock);
    let glimmer=reflection*(1.0+detail_fade*0.38*(eddy-0.5))+vec3f(0.83,0.91,0.95)*foam*light;
    let fringe=pixel+min(0.000041,0.13*half_width);
    let mask=(1.0-smoothstep(-fringe,fringe,best))*min(1.0,half_width/pixel);
    return mix(land_color,mix(wet,glimmer,mask),1.0-smoothstep(0.52,1.5,range));
}

fn planet(p: vec3f, n: vec3f, eye: vec3f, data: vec2f, range: f32, angular_pixel:f32) -> vec3f {
    let sun = sun_layer.xyz;
    let q = p*(1.0+max(0.0,data.x));
    let zoom=1.0-smoothstep(0.03,0.36,range);
    let fine = detail(p*1.1,n)+0.45*detail(p*4.8,n)+env.climate.w*close_detail(q,n,range);
    let slope = 1.0-clamp(dot(n,p),0.0,1.0);
    var waves:Swell;
    var level=0.0;
    let pixel=range*sea.scale.x*angular_pixel;
    if data.x<0.002 && env.style.x!=3.0 {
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
    let normal=normalize(mix(p-waves.slope,n+(0.29+0.27*zoom)*fine.xyz,land));
    let nl = dot(p,sun);
    let day = smoothstep(-0.09,0.08,nl);
    let light = (max(0.0,dot(normal,sun))+0.10*zoom*max(0.0,nl))*day;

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
        var local = mix(1.0+grain*0.62,trees,canopy);
        local = mix(local,stone,rock);
        let fissure = 1.0-smoothstep(0.0,0.21,granules(q*210.0+fine.w*0.13));
        let frost = (1.0-fissure*0.42+grain*0.31);
        local = mix(local,frost,snow*(1.0-0.65*rock));
        if env.style.y==1.0 {
            let ripple = sin(dot(q,vec3f(12300.0,4290.0,5060.0))+noise(q*630.0)*5.0);
            local = mix(local,1.0+ripple*0.21+grain*0.4,1.0-rock);
        }
        if env.style.x==3.0 {veins=fissure*smoothstep(0.44,0.69,noise(q*187.0))*zoom;}
        if env.style.x==4.0 {veins=pow(crowns,4.0)*smoothstep(0.65,0.92,noise(q*1300.0))*canopy*zoom;}
        soil*=max(0.18,mix(1.0,local,zoom*env.climate.w));
    }

    let shelf = exp(min(0.0,elevation)*690.0);
    let lighting=vec3f(0.008,0.014,0.028)+1.44*light;
    var color=soil*lighting;
    if env.style.x==3.0 {
        color=mix(mix(env.colors[0].rgb,env.colors[1].rgb,shelf)*lighting,color,land);
    } else if polar<1.0 {
        let depth=-elevation*sea.scale.x;
        let damp=1.0-smoothstep(0.0,3.0+0.22*sea.wind.w,-depth);
        color*=1.0-0.42*zoom*damp;
        if land<1.0 {
            color=mix(ocean_color(p,eye,waves,max(0.0,depth),pixel,range),color,land);
        }
    }
    color=mix(color,env.colors[7].rgb*lighting,polar);
    if land>0.0 && env.style.x!=3.0 {
        color=mix(color,stream(p,eye,range,angular_pixel*range,light,color),land*(1.0-polar));
    }
    color*=mix(vec3f(1.0),sun_transmission(q),day);
    if weather.y*forecast.state.w>0.0 && nl>0.0 && length(q)<1.067 {
        color*=cloud_light(q,true);
    }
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
    if layer>0.5 {return vec4f(moon(p,n,eye,in.uv.y,range),1.0);}
    let air=atmosphere(offset,eye,range,jitter);
    return vec4f(air.radiance+air.transmission*planet(p,n,eye,in.uv,range,angular_pixel),1.0);
}

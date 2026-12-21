import bevy_pbr::render::{forward_io::VertexOutput, mesh_view_bindings::view};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> center_radius: vec4f;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> sun_layer: vec4f;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> weather: vec4f;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var rock: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var rock_sampler: sampler;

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

fn clouds(p: vec3f) -> f32 {
    let angle = weather.x*0.015 + 0.46*p.y + 0.065*sin(9.0*p.y);
    let q = vec3f(p.x*cos(angle)-p.z*sin(angle),p.y,p.x*sin(angle)+p.z*cos(angle));
    let pos = q*6.0 + weather.z;
    let warp = vec3f(fractal(pos),fractal(pos+47.0),fractal(pos-14.0));
    let cover = fractal(pos*1.8+warp*4.2);
    return weather.y*smoothstep(0.51,0.75,cover)*smoothstep(0.31,0.59,warp.x);
}

fn moon(p: vec3f, n: vec3f, eye: vec3f, albedo: f32) -> vec3f {
    let fine = detail(p*1.7,n)+0.44*detail(p*6.7,n);
    let normal = normalize(n+fine.xyz*0.19);
    let incidence = max(dot(normal,sun_layer.xyz),0.0);
    let facing = max(dot(normal,eye),0.0);
    let horizon = smoothstep(-0.08,0.09,dot(p,sun_layer.xyz));
    let diffuse = incidence/(0.23+incidence+facing);
    let tone = clamp(albedo+fine.w*0.115,0.09,1.0);
    let regolith = mix(vec3f(0.095,0.098,0.109),vec3f(0.84,0.78,0.72),tone*tone);
    return regolith*(vec3f(0.024,0.033,0.056)+1.85*diffuse*horizon);
}

fn planet(p: vec3f, n: vec3f, eye: vec3f, data: vec2f) -> vec3f {
    let sun = sun_layer.xyz;
    let fine = detail(p*1.1,n)+0.45*detail(p*4.8,n);
    let slope = 1.0-clamp(dot(n,p),0.0,1.0);
    let elevation = data.x + fine.w*0.00085;
    let wet = data.y + fine.w*0.22;
    let latitude = abs(p.y) + fine.w*0.06;
    let land = smoothstep(-0.00012,0.00012,elevation);
    let polar = smoothstep(0.84,0.94,latitude+0.055*data.y);
    let snow = smoothstep(0.013,0.021,elevation+0.018*latitude*latitude-0.02*slope);
    let flow = vec3f(weather.x*0.008,0.0,0.0);
    let wave = detail(p*1.9+flow,p).xyz+detail(p*2.9-flow,p).xyz;
    let normal = normalize(mix(p+0.048*wave,n+0.29*fine.xyz,land));
    let nl = dot(p,sun);
    let day = smoothstep(-0.09,0.08,nl);
    let light = max(0.0,dot(normal,sun))*day;
    let facing = max(dot(eye,p),0.0);

    let arid = vec3f(0.58,0.35,0.155);
    let grass = vec3f(0.16,0.225,0.068);
    let forest = vec3f(0.028,0.106,0.051);
    let moisture = wet-0.24*exp(-80.0*(latitude-0.37)*(latitude-0.37));
    var soil = mix(arid,grass,smoothstep(0.04,0.4,moisture));
    soil = mix(soil,forest,smoothstep(0.31,0.64,moisture));
    soil = mix(soil,vec3f(0.52,0.41,0.26),1.0-smoothstep(0.0,0.0008,elevation));
    soil = mix(soil,vec3f(0.195,0.168,0.153),smoothstep(0.004,0.014,elevation+slope*0.045));
    soil = mix(soil,vec3f(0.91,0.95,1.0),snow);
    soil *= max(0.2,1.0+fine.w*0.52);

    let shelf = exp(min(0.0,elevation)*690.0);
    let ocean = mix(vec3f(0.003,0.027,0.082),vec3f(0.017,0.32,0.31),shelf);
    let glint = max(dot(reflect(-sun,normal),eye),0.0);
    let fresnel = pow(1.0-facing,4.0);
    let reflection = (0.23*pow(glint,36.0)+2.7*pow(glint,360.0))*(1.0-land)*day;
    let base = mix(mix(ocean,soil,land),vec3f(0.79,0.88,0.95),polar);
    let shade = clouds(normalize(p+0.013*sun));
    let cover = clouds(normalize(p+0.012*eye));
    var color = base*(vec3f(0.008,0.014,0.028)+1.44*light)+vec3f(1.0,0.91,0.76)*reflection;
    color *= 1.0-0.58*shade;
    color = mix(color,vec3f(1.29,1.31,1.35)*(0.012+max(0.0,nl)),cover);
    let haze = vec3f(0.075,0.28,0.68)*(0.035+0.68*fresnel+0.16*pow(1.0-facing,2.0));
    return color+haze*smoothstep(-0.2,0.52,nl);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4f {
    let pos = in.world_position.xyz;
    let p = normalize(pos-center_radius.xyz);
    let eye = normalize(view.world_position-pos);
    let n = normalize(in.world_normal);
    let layer = sun_layer.w;
    if layer>2.5 {return vec4f(sky(-eye),1.0);}
    if layer>1.5 {
        let distance = length(cross(pos,eye));
        let outer = max(0.0,distance-1.0);
        let thickness = exp(-outer*104.0)*(1.0-smoothstep(1.04,1.067,distance));
        let day = smoothstep(-0.25,0.46,dot(p,sun_layer.xyz));
        let light = mix(vec3f(0.49,0.16,0.06),vec3f(0.11,0.46,1.12),day);
        return vec4f(light,day*thickness*smoothstep(0.88,1.0,distance)*0.64);
    }
    if layer>0.5 {return vec4f(moon(p,n,eye,in.uv.y),1.0);}
    return vec4f(planet(p,n,eye,in.uv),1.0);
}

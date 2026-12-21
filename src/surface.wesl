import bevy_pbr::render::{forward_io::VertexOutput, mesh_view_bindings::view};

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

fn clouds(p: vec3f) -> f32 {
    if weather.y * env.climate.z < 0.001 {return 0.0;}
    let angle = weather.x*0.015 + 0.46*p.y + 0.065*sin(9.0*p.y);
    let q = vec3f(p.x*cos(angle)-p.z*sin(angle),p.y,p.x*sin(angle)+p.z*cos(angle));
    let pos = q*6.0 + weather.z;
    let warp = vec3f(fractal(pos),fractal(pos+47.0),fractal(pos-14.0));
    let cover = fractal(pos*1.8+warp*4.2);
    return saturate(weather.y*env.climate.z*smoothstep(0.51,0.75,cover)*smoothstep(0.31,0.59,warp.x));
}

fn close_detail(p: vec3f, n: vec3f, range: f32) -> vec4f {
    var v = vec4f(0.0);
    if range < 0.6 {
        v += (1.0-smoothstep(0.08,0.6,range))*detail(p*17.0,n);
        v += (1.0-smoothstep(0.01,0.13,range))*0.64*detail(p*89.0,n);
        v += (1.0-smoothstep(0.006,0.04,range))*0.35*detail(p*323.0,n);
    }
    return v;
}

fn moon(p: vec3f, n: vec3f, eye: vec3f, albedo: f32, range: f32) -> vec3f {
    let fine = detail(p*1.7,n)+0.44*detail(p*6.7,n)+close_detail(p,n,range);
    let normal = normalize(n+fine.xyz*0.19);
    let incidence = max(dot(normal,sun_layer.xyz),0.0);
    let facing = max(dot(normal,eye),0.0);
    let horizon = smoothstep(-0.08,0.09,dot(p,sun_layer.xyz));
    let diffuse = incidence/(0.23+incidence+facing);
    let tone = clamp(albedo+fine.w*0.115,0.09,1.0);
    let regolith = mix(vec3f(0.095,0.098,0.109),vec3f(0.84,0.78,0.72),tone*tone);
    return regolith*(vec3f(0.024,0.033,0.056)+1.85*diffuse*horizon);
}

fn planet(p: vec3f, n: vec3f, eye: vec3f, data: vec2f, range: f32) -> vec3f {
    let sun = sun_layer.xyz;
    let fine = detail(p*1.1,n)+0.45*detail(p*4.8,n)+env.climate.w*close_detail(p,n,range);
    let slope = 1.0-clamp(dot(n,p),0.0,1.0);
    let elevation = data.x + fine.w*0.00085;
    let region = fractal(p*18.0 + weather.z)-0.5;
    let wet = data.y + fine.w*0.14 + region*0.38 + env.climate.y;
    let latitude = abs(p.y) + fine.w*0.035;
    let heat = 0.86-latitude*latitude+env.climate.x+region*0.24;
    let land = smoothstep(-0.00012,0.00012,elevation);
    let polar = 1.0-smoothstep(-0.05,0.08,heat);
    let cold = heat-elevation*42.0+0.46*slope;
    let snow = 1.0-smoothstep(-0.08,0.19,cold);
    let flow = vec3f(weather.x*0.008,0.0,0.0);
    let wave = detail(p*1.9+flow,p).xyz+detail(p*2.9-flow,p).xyz+close_detail(p+0.013*flow,p,range).xyz;
    let normal = normalize(mix(p+0.048*wave,n+0.29*fine.xyz,land));
    let nl = dot(p,sun);
    let day = smoothstep(-0.09,0.08,nl);
    let light = max(0.0,dot(normal,sun))*day;
    let facing = max(dot(eye,p),0.0);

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
    soil *= max(0.2,1.0+fine.w*0.52);

    let shelf = exp(min(0.0,elevation)*690.0);
    let ocean = mix(env.colors[0].rgb,env.colors[1].rgb,shelf);
    let glint = max(dot(reflect(-sun,normal),eye),0.0);
    let fresnel = pow(1.0-facing,4.0);
    let reflection = (0.23*pow(glint,36.0)+2.7*pow(glint,360.0))*(1.0-land)*day;
    let base = mix(mix(ocean,soil,land),env.colors[7].rgb,polar);
    let shade = clouds(normalize(p+0.013*sun));
    let cover = clouds(normalize(p+0.012*eye))*smoothstep(0.02,0.11,range);
    var color = base*(vec3f(0.008,0.014,0.028)+1.44*light)+vec3f(1.0,0.91,0.76)*reflection;
    color *= 1.0-0.58*shade;
    // Molten channels and bioluminescent forest margins remain visible at night.
    if env.style.x==3.0 {
        let crust = smoothstep(-0.22,0.21,region+fine.w*0.32);
        color += vec3f(2.1,0.26,0.018)*(1.0-land)*(0.22+1.2*crust+shelf);
    }
    if env.style.x==4.0 {
        color += vec3f(0.22,0.93,0.82)*smoothstep(0.18,0.44,region+fine.w*0.17)*canopy*land*(1.0-day*0.88);
    }
    let air = env.sky.rgb;
    color = mix(color,(vec3f(1.18)+air*0.22)*(0.012+max(0.0,nl)),cover);
    let haze = air*env.sky.w*(0.023+0.48*fresnel+0.11*pow(1.0-facing,2.0));
    return color+haze*smoothstep(-0.2,0.52,nl);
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
    let layer = sun_layer.w;
    if layer>4.5 {return corona(offset,eye);}
    if layer>3.5 {return vec4f(photosphere(p,eye),1.0);}
    if layer>2.5 {return vec4f(sky(-eye),1.0);}
    if layer>1.5 {
        // Integrate the visible segment, clipped to the observer when inside.
        let observer = local_dir(view.world_position-center_radius.xyz)/center_radius.w;
        let length_in_air = min(length(offset-observer),max(0.0,-2.0*dot(offset,eye)));
        let step_size = length_in_air/12.0;
        var density = 0.0;
        for (var i=0; i<12; i++) {
            let sample_pos = offset + eye*((f32(i)+0.5)*step_size);
            density += exp(-max(0.0,length(sample_pos)-1.0)*94.0)*step_size;
        }
        let midpoint = normalize(offset+0.5*length_in_air*eye);
        let day = smoothstep(-0.25,0.46,dot(midpoint,sun_layer.xyz));
        let light = mix(vec3f(0.49,0.16,0.06),env.sky.rgb*1.14,day);
        return vec4f(light,day*(1.0-exp(-4.3*density*env.sky.w)));
    }
    let range = length(view.world_position-pos)/center_radius.w;
    if layer>0.5 {return vec4f(moon(p,n,eye,in.uv.y,range),1.0);}
    return vec4f(planet(p,n,eye,in.uv,range),1.0);
}

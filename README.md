# Bevy Planet Engine

A seeded ocean world and a cratered satellite, generated in Rust and rendered in Bevy. Inspired by Sebastian Lague’s [Coding Adventure on procedural moons and planets](https://www.youtube.com/watch?v=lctXaT9pxA0).

## Design references

The [archived video description](https://archive.ventilaar.net/watch?v=lctXaT9pxA0) preserves the original URLs. This is an independent implementation.

- [Four ways to create a mesh for a sphere](https://medium.com/game-dev-daily/four-ways-to-create-a-mesh-for-a-sphere-d7956b825db4) compares area distortion and sampling error. A shared-vertex icosphere keeps samples away from the pole crowding of latitude grids.
- [Red Blob Games on spherical Voronoi regions](https://www.redblobgames.com/x/1842-delaunay-voronoi-sphere/) motivates jittered Fibonacci sites. The difference between the nearest two distances identifies plate margins without building a Delaunay mesh.
- [Inigo Quilez on smooth minimum](https://iquilezles.org/articles/smin/) ([archive](https://archive.ph/9Z4dZ)) gives the polynomial blend for joining impact bowls, floors and ejecta.
- [Ben Golus on triplanar normal mapping](https://bgolus.medium.com/normal-mapping-for-a-triplanar-shader-10bf39dca05a) explains how to orient projected normals before blending. This avoids a longitude seam and preserves the underlying surface normal.
- [KinoBloom](https://github.com/keijiro/KinoBloom) is the visual reference for highlight diffusion. Bevy provides the HDR bloom pass.
- [Textures.com](https://www.textures.com/) is the video’s material library reference. All surface detail here is generated locally. No third-party texture downloads or accounts are required.

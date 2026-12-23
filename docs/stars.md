# Building a procedural star

Look closely at a star and you'll see bright granules moving across its surface, with darker spots that turn as the star rotates. Change the seed to get a different pattern, or rotate the parent entity to bring the far side into view.

The renderer draws the visible surface, or photosphere, on an opaque sphere. A larger transparent sphere carries the corona. Each generated planet and moon takes its light direction from the nearest star. For a softer glow around the edge, enable bloom on your camera.

## Research and implementation

1. [Worley, A Cellular Texture Basis Function, SIGGRAPH 1996](https://raytracing-bg.net/sites/default/files/cell_tex/worley-illustrated.pdf). In `granules`, track the two smallest squared distances to jittered sites in 27 neighbouring cells. The gap between the two distances approaches zero at a cell boundary, giving the dark lanes. The fixed search and single site per cell trade accuracy for bounded GPU cost.
2. [Hestroffer & Magnan, Wavelength dependency of the Solar limb darkening, 1998](https://www.physics.hmc.edu/faculty/esin/a101/limbdarkening.pdf). In `photosphere`, let μ be the cosine between the local normal and view direction. Apply the quadratic profile I(μ)/I(1) = 1 − 0.47(1 − μ) − 0.23(1 − μ)². These two coefficients are artistic choices for a broadband image.
3. [Gadun, Solanki & Johannesson, Two-dimensional simulation of solar granulation, 1999](https://www2.mps.mpg.de/dokumente/publikationen/solanki/j101.pdf). This paper describes radiation hydrodynamics and observations of granulation. It provides the physical reference for the contrast and motion. Here, noise distorts cellular coordinates over time to approximate the changing pattern.
4. [Procedural Star Rendering](https://icewyrmgames.github.io/examples/procedural-star-rendering/) is a practical graphics walkthrough of time-varying noise, spots, glow and colour. This implementation uses a latitude mask over warped fractal noise and samples radial streamers at the closest point of each view ray to the centre.

## Scope

The surface shader in [surface.wesl](../src/surface.wesl) exaggerates granule size to keep the structure visible at screen resolution. Temperature selects a display palette. Activity controls spot contrast and the strength of the corona. Neither the colour nor brightness is calibrated for astrophotometry. The closest star sets the light direction on generated surfaces. For lighting standard Bevy materials, add a Bevy light to the star root. The engine leaves exposure, physical light units and shadows to the host game.

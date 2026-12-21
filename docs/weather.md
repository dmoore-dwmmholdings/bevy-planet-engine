# Light and weather

The source links came from the full descriptions of Sebastian Lague’s [Atmosphere](https://gridvids.com/sebastian-lague/coding-adventure-atmosphere) and [Clouds](https://gridvids.com/sebastian-lague/coding-adventure-clouds) episodes. The implementation uses Bevy materials and planet-local coordinates. Distances are measured in body radii.

## Light paths

[Sean O’Neil’s GPU Gems chapter](https://developer.nvidia.com/gpugems/gpugems2/part-ii-shading-lighting-and-shadows/chapter-16-accurate-atmospheric-scattering) describes attenuation along the paths from the light to a sample and from the sample to the camera. [Nishita et al. (1993)](https://www-graphics.stanford.edu/courses/cs348c-95-fall/reader/display/) is the earlier Earth-from-space reference. The [archived paper link](https://web.archive.org/web/20240828183804/http://nishitalab.org/user/nis/cdrom/sig93_nis.pdf) was unavailable during implementation.

The shader intersects the view ray with a shell of radius 1.07, clips it to the observer and stops at the actual terrain fragment or the far shell. Both paths call the same integrator. Each step estimates how much sunlight reaches that position through two exponential density profiles, using five additional samples concentrated toward the start of the light ray. The planet blocks light below the local horizon. The view ray accumulates radiance front to back and attenuates everything behind each step.

The molecular contribution has a Rayleigh phase function. A shorter aerosol layer has a forward-scattering Henyey–Greenstein lobe. RGB coefficients derive from the selected sky swatch. This preserves alien palettes and allows low-angle sunlight to lose the most strongly scattered colors. The coefficients, scale heights and exposure are artistic. See the [discussion of human color perception](https://physics.stackexchange.com/questions/28895/why-is-the-sky-not-purple) and [scattering overview](https://en.wikipedia.org/wiki/Scattering) for background.

## Cloud research

- [Schneider and Vos, SIGGRAPH 2015](https://d3d3g8mu99pzk9.cloudfront.net/AndrewSchneider/The-Real-time-Volumetric-Cloudscapes-of-Horizon-Zero-Dawn.pdf) describe separate weather signals for coverage, type and precipitation, plus noise at multiple scales. [Nubis (2017)](https://www.guerrilla-games.com/read/nubis-authoring-real-time-volumetric-cloudscapes-with-the-decima-engine) develops the weather and noise techniques further.
- [Real-Time Volumetric Rendering](https://patapom.com/topics/Revision2013/Revision%202013%20-%20Real-time%20Volumetric%20Rendering%20Course%20Notes.pdf) explains how to integrate light and extinction in a participating medium. The [GameDev.net discussion](https://www.gamedev.net/forums/topic/680832-horizonzero-dawn-cloud-system/) illustrates practical coverage and mapping choices. The linked [DiVA thesis](https://www.diva-portal.org/smash/get/diva2:1223894/FULLTEXT01.pdf) was inaccessible during the research.
- [Stormscapes (2020)](https://research.google/pubs/stormscapes-simulating-cloud-dynamics-in-the-now/) models convective cloud formation and storms using atmospheric simulation. This engine takes a cheaper procedural approach for many planets on screen and reproducible seeking in the tour.

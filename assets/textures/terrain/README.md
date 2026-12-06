# Terrain material textures

Eight tiling PBR materials, one per `pop_render::style::Layer`, in that
order: grass, sand, dirt, rock, snow, gravel, ash, moss. For each there is
an albedo, a normal map and an "ORH" map (occlusion, roughness, height in
R, G, B), all 1024×1024.

They are not taken from the game. The albedo sources were generated with
fal (`google/nano-banana-2.1`, 1:1, 2K, PNG; eight images, about $0.53 in
total) and then baked:

```bash
cargo run --release -p pop-texbake -- assets/textures/terrain/source assets/textures/terrain
```

The bake flattens large scale lighting, makes the image tile (half-offset
cross-fade that preserves contrast), and derives height, normal, occlusion
and roughness from the albedo. The 2048×2048 sources (`source/<name>.png`)
are not committed; regenerate them with the prompts below.

Every prompt has the same frame, with the material description in the
middle:

> Seamless tileable texture, top-down orthographic photogrammetry scan of
> **…** covering the whole frame, about 3 metres across. **…** Perfectly
> flat even diffuse overcast lighting, no shadows, no highlights, no
> vignette, no perspective, no objects, no text. Uniform detail density edge
> to edge, PBR albedo map for a game terrain.

| Material | Description |
| --- | --- |
| grass | short wild meadow grass. Dense fine green grass blades with subtle variation, a few tiny clover leaves and dry blades. |
| sand | fine pale golden beach sand. Very subtle soft wind ripples, tiny grains, a few minute shell fragments. |
| dirt | dry brown earth soil. Compacted dirt with fine crumbs, small clods, tiny pebbles and a few dry roots. |
| rock | a weathered grey-brown cliff rock face, about 4 metres across. Layered fractured stone with cracks, strata and small ledges, slightly rough, neutral grey with warm tints. |
| snow | fresh white snow. Soft powdery surface with very subtle wind-sculpted drifts and fine sparkling grain, almost uniform white with faint blue-grey tonal variation. |
| gravel | grey gravel and small rounded pebbles. Mixed stones from 1 to 6 centimetres, densely packed, grey with muted blue and tan tones, some coarse sand between. |
| ash | dark volcanic ground. Charcoal-black cooled basalt lava crust with fine cracks, cinders and grey ash dust in the crevices. |
| moss | a dark lush forest floor. Deep green moss cushions, small fern leaves, clover and scattered fallen leaves and twigs on dark humus. |

The colours barely matter: the terrain shader pulls each layer to the
colour the level's landscape style paints at that altitude and keeps only
the texture's variation.

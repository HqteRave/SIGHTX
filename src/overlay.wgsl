@group(0) @binding(0) var shape: texture_2d<f32>;
@group(0) @binding(1) var<uniform> settings: vec4<u32>;
@vertex fn vertex(@builtin(vertex_index) id:u32) -> @builtin(position) vec4<f32> {
    let xy = vec2<f32>(f32((id << 1u) & 2u), f32(id & 2u));
    return vec4<f32>(xy * 2.0 - 1.0, 0., 1.);
}
@fragment fn fragment(@builtin(position) pos:vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    var ink = textureLoad(shape, p, 0);
    if settings.y != 0u && ink.a == 0.0 && all(p > vec2<i32>(0)) && all(p < vec2<i32>(100)) {
        for(var y = -1; y <= 1; y++) {
            for(var x = -1; x <= 1; x++) {
                ink.a = max(ink.a, textureLoad(shape, p + vec2<i32>(x,y), 0).a);
            }
        }
        ink = vec4<f32>(0.,0.,0.,ink.a);
    }
    let alpha = (u32(round(ink.a*255.0))*settings.x+50u)/100u;
    return vec4<f32>(ink.rgb, f32(alpha)/255.0);
}

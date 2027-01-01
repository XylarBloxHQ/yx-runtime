import os
import struct
import subprocess
import sys
import tempfile
from dataclasses import dataclass, field

FLAT, VOLUME, CUBE, PIXEL_BUFFER = 1, 2, 3, 4
FLOAT, UINT = 0, 2
NEAREST, LINEAR = 0, 1
STAGES = ["vert", "frag", "comp"]
TABLE_SIZE = 50

HEADER = """#version 460
#extension GL_EXT_buffer_reference : require
#extension GL_EXT_shader_explicit_arithmetic_types_int64 : require
#extension GL_EXT_scalar_block_layout : require
#extension GL_EXT_samplerless_texture_functions : require
"""

INTERFACE = {
    "vert": """
        layout(location=0) in vec2 p;
        layout(location=1) in vec4 col;
        layout(location=0) out vec4 c;
        layout(location=1) out vec2 uv;
    """,
    "frag": """
        layout(location=0) in vec4 c;
        layout(location=1) in vec2 uv;
        layout(location=0) out vec4 o;
    """,
    "comp": """
        layout(local_size_x_id=0, local_size_y_id=1, local_size_z_id=2) in;
    """,
}


@dataclass
class Buffer:
    index: int
    offset: int
    name: str
    body: str
    written: bool = False


@dataclass
class Shader:
    name: str
    stage: str
    source: str
    buffers: list = field(default_factory=list)
    resources: list = field(default_factory=list)

    def variants(self):
        if any(not buffer.written for buffer in self.buffers):
            return [True, False]
        return [False]


def attribute(location, components):
    return f"i {location} {FLOAT} {components}"


def texture(index, binding, shape=FLAT, kind=FLOAT, count=1, layers=False, written=False):
    flags = f"{int(layers)} 0 0 {int(written)} {int(written)}"
    return f"t {index} {count} {binding} {shape} {kind} {flags}"


def sampler(index, binding, fixed_filter=None):
    if fixed_filter is None:
        return f"s {index} {binding}"
    return f"s {index} {binding} {fixed_filter} {fixed_filter} 0 0 0 0 1 0 1 0 1000 0"


def declare_buffers(shader, as_blocks):
    descriptor_set = int(shader.stage == "frag")
    declarations = ""
    pushed = ""
    about = []
    for buffer in shader.buffers:
        name = buffer.name
        constant = not buffer.written
        block = as_blocks and constant
        about.append(
            f"b {buffer.index} {buffer.offset} {int(buffer.written)} {int(constant)} "
            f"{16 if constant else 0} {int(block)}"
        )
        if block:
            declarations += (
                f"layout(set={descriptor_set}, binding={64 + buffer.index}, scalar) "
                f"uniform U{name} {{ {buffer.body} }} {name};\n"
            )
        else:
            access = "readonly" if constant else ""
            declarations += (
                f"layout(buffer_reference, scalar) {access} buffer U{name} {{ {buffer.body} }};\n"
            )
            pushed += f"layout(offset={buffer.offset}) U{name} {name};"
    if pushed:
        declarations += f"layout(push_constant) uniform P {{ {pushed} }};\n"
    push_size = max((buffer.offset + 8 for buffer in shader.buffers), default=0)
    return declarations, about + [f"p {push_size}"]


def compile_shader(shader, declarations, folder):
    path = os.path.join(folder, f"{shader.name}.{shader.stage}")
    with open(path, "w") as file:
        file.write(HEADER + INTERFACE[shader.stage] + declarations + shader.source)
    result = subprocess.run(
        ["glslangValidator", "--quiet", "--target-env", "vulkan1.3", "-V", path, "-o", path + ".spv"],
        capture_output=True,
        text=True,
    )
    if result.returncode:
        sys.exit(f"{shader.name}: {result.stdout}")
    with open(path + ".spv", "rb") as file:
        return file.read()


def describe(shader, about):
    lines = [f"n {shader.name}", f"S {STAGES.index(shader.stage)}", "l 0 0 0", "d 0"]
    lines += about + shader.resources
    if shader.stage == "frag":
        lines.append("o 0 0 4")
    return ("\n".join(lines) + "\n").encode()


vertex = Shader(
    "vmain",
    "vert",
    """
    void main() {
        gl_Position = vec4(p * u.scale + u.move.xy + u.move.zw * gl_InstanceIndex, u.z, 1);
        c = col;
        uv = vec2(p.x * .5 + .5, .5 - p.y * .5);
    }
    """,
    buffers=[Buffer(1, 0, "u", "vec4 move; float z; float scale;")],
    resources=[attribute(0, 2), attribute(1, 4)],
)

plain_color = Shader("fcolor", "frag", "void main() { o = c; }")

one_texture = Shader(
    "ftex",
    "frag",
    """
    layout(set=1, binding=0) uniform texture2D t;
    layout(set=1, binding=1) uniform sampler s;
    void main() { o = texture(sampler2D(t, s), uv); }
    """,
    resources=[texture(0, 0), sampler(0, 1)],
)

constant_color = Shader(
    "fconst",
    "frag",
    "void main() { o = u.k; }",
    buffers=[Buffer(0, 96, "u", "vec4 k;")],
)

two_textures = Shader(
    "fmany",
    "frag",
    """
    layout(set=1, binding=0) uniform texture2D t;
    layout(set=1, binding=1) uniform texture2D t2;
    layout(set=1, binding=2) uniform sampler s;
    void main() {
        o = texture(sampler2D(t, s), uv) * u.k + texture(sampler2D(t2, s), uv) * w.k;
    }
    """,
    buffers=[Buffer(0, 96, "u", "vec4 k;"), Buffer(1, 104, "w", "vec4 k;")],
    resources=[texture(0, 0), texture(1, 1), sampler(0, 2)],
)

more_textures_than_push_data_can_hold = Shader(
    "ftable",
    "frag",
    "".join(
        f"layout(set=1, binding={i}) uniform texture2D t{i};\n" for i in range(TABLE_SIZE)
    )
    + f"layout(set=1, binding={TABLE_SIZE}) uniform sampler s;\n"
    + "void main() {\n    o = vec4(0);\n"
    + "".join(f"    o += texelFetch(t{i}, ivec2(0), 0) * {i + 1}.0;\n" for i in range(TABLE_SIZE))
    + "}\n",
    resources=[texture(i, i) for i in range(TABLE_SIZE)] + [sampler(0, TABLE_SIZE)],
)

array_of_textures = Shader(
    "farray",
    "frag",
    """
    layout(set=1, binding=0) uniform texture2D t[4];
    layout(set=1, binding=1) uniform sampler s;
    void main() {
        o = vec4(0);
        for (int i = 0; i < 4; i++) o += texelFetch(t[i], ivec2(0), 0) * float(1 << i);
        o += texture(sampler2D(t[3], s), uv) * 0;
    }
    """,
    resources=[texture(0, 0, count=4), sampler(0, 1)],
)


def sampler_inside_the_shader(name, fixed_filter):
    return Shader(
        name,
        "frag",
        """
        layout(set=1, binding=0) uniform texture2D t;
        layout(set=1, binding=1) uniform sampler s;
        void main() { o = textureLod(sampler2D(t, s), uv, 0); }
        """,
        resources=[texture(0, 0), sampler(0, 1, fixed_filter)],
    )


fill_a_buffer = Shader(
    "cfill",
    "comp",
    """
    void main() {
        uint i = gl_GlobalInvocationID.x;
        B.v[i] = B.v[i] * 2 + i + u.add;
    }
    """,
    buffers=[Buffer(0, 0, "B", "uint v[];", written=True), Buffer(1, 8, "u", "uint add;")],
)

fill_a_texture = Shader(
    "ctex",
    "comp",
    """
    layout(set=0, binding=0) writeonly uniform image2D t;
    void main() {
        vec2 place = vec2(gl_GlobalInvocationID.xy) / 255.0;
        imageStore(t, ivec2(gl_GlobalInvocationID.xy), vec4(place, 0.2, 1));
    }
    """,
    resources=[texture(0, 0, written=True)],
)

nothing_bound = Shader(
    "cnone",
    "comp",
    """
    layout(set=0, binding=0) uniform texture2D a;
    layout(set=0, binding=1) uniform texture3D v;
    layout(set=0, binding=2) uniform textureCube q;
    layout(set=0, binding=3) uniform texture2DArray l;
    layout(set=0, binding=4) writeonly uniform image2D w;
    layout(set=0, binding=5) uniform sampler s;
    void main() {
        B.v[0] = textureLod(sampler2D(a, s), vec2(.5), 0);
        B.v[1] = textureLod(sampler3D(v, s), vec3(.5), 0);
        B.v[2] = textureLod(samplerCube(q, s), vec3(1, 0, 0), 0);
        B.v[3] = textureLod(sampler2DArray(l, s), vec3(.5), 0);
        B.v[4] = texelFetch(a, ivec2(3), 0);
        imageStore(w, ivec2(0), vec4(1));
    }
    """,
    buffers=[Buffer(0, 0, "B", "vec4 v[];", written=True)],
    resources=[
        texture(0, 0),
        texture(1, 1, shape=VOLUME),
        texture(2, 2, shape=CUBE),
        texture(3, 3, layers=True),
        texture(4, 4, written=True),
        sampler(0, 5),
    ],
)

pixels_of_a_buffer = Shader(
    "ctexel",
    "comp",
    """
    layout(set=0, binding=0) uniform utextureBuffer a;
    layout(set=0, binding=1, r32ui) uniform uimageBuffer b;
    layout(set=0, binding=2, r32ui) uniform uimage2D n;
    void main() {
        int i = int(gl_GlobalInvocationID.x);
        imageStore(b, i, uvec4(texelFetch(a, i).x * 3 + imageLoad(b, i).x));
        imageAtomicAdd(n, ivec2(i & 3, 0), uint(i));
    }
    """,
    resources=[
        texture(0, 0, shape=PIXEL_BUFFER, kind=UINT),
        texture(1, 1, shape=PIXEL_BUFFER, kind=UINT, written=True),
        texture(2, 2, kind=UINT, written=True),
    ],
)

lit_scene = Shader(
    "fscene",
    "frag",
    """
    layout(set=1, binding=0) uniform texture2D t;
    layout(set=1, binding=1) uniform texture2D bumps;
    layout(set=1, binding=2) uniform texture2D shadow;
    layout(set=1, binding=3) uniform sampler s;
    void main() {
        vec3 base = texture(sampler2D(t, s), uv * 4).rgb * c.rgb;
        vec3 n = normalize(texture(sampler2D(bumps, s), uv * 4).rgb - vec3(.4, .4, 0));
        float lit = 0;
        for (int i = 0; i < 4; i++) {
            vec2 step = vec2(i & 1, i >> 1) / 2048;
            lit += texture(sampler2D(shadow, s), uv + step).r > gl_FragCoord.z ? .25 : .1;
        }
        vec3 sum = base * .2;
        for (int i = 0; i < 4; i++) {
            vec3 way = normalize(vec3(sin(i * 1.7), cos(i * 2.3), 1.5) - vec3(uv, 0));
            float glow = pow(max(dot(n, normalize(way + vec3(0, 0, 1))), 0), 32);
            sum += base * max(dot(n, way), 0) * lit + glow * u.k.rgb;
        }
        o = vec4(sum, u.k.a);
    }
    """,
    buffers=[Buffer(0, 96, "u", "vec4 k;")],
    resources=[texture(0, 0), texture(1, 1), texture(2, 2), sampler(0, 3)],
)

blurred = Shader(
    "fblur",
    "frag",
    """
    layout(set=1, binding=0) uniform texture2D t;
    layout(set=1, binding=1) uniform sampler s;
    void main() {
        vec2 step = 1.5 / vec2(textureSize(t, 0));
        o = vec4(0);
        for (int y = -1; y <= 1; y++)
            for (int x = -1; x <= 1; x++)
                o += textureLod(sampler2D(t, s), uv + vec2(x, y) * step, 0) / 9;
    }
    """,
    resources=[texture(0, 0), sampler(0, 1)],
)

SHADERS = [
    vertex,
    lit_scene,
    blurred,
    plain_color,
    one_texture,
    constant_color,
    two_textures,
    more_textures_than_push_data_can_hold,
    array_of_textures,
    sampler_inside_the_shader("fnear", NEAREST),
    sampler_inside_the_shader("flinear", LINEAR),
    fill_a_buffer,
    fill_a_texture,
    nothing_bound,
    pixels_of_a_buffer,
]


def main(path):
    library = b""
    count = 0
    with tempfile.TemporaryDirectory() as folder:
        for shader in SHADERS:
            for as_blocks in shader.variants():
                declarations, about = declare_buffers(shader, as_blocks)
                code = compile_shader(shader, declarations, folder)
                text = describe(shader, about)
                library += struct.pack("<II", len(text), len(code)) + text + code
                count += 1
    with open(path, "wb") as file:
        file.write(b"FBSP" + struct.pack("<I", count) + library)


main(sys.argv[1])

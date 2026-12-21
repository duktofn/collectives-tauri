//! Syntax highlighting registry for all 94 canonical extensions + 17 custom
//! stream grammars (`Zig`, `HLSL`/ShaderLab/CG, `GLSL`, `WGSL`, `GDScript`,
//! `Elixir`, `GraphQL`, `Terraform`/HCL, `Nix`, `Prisma`, `Solidity`, `Makefile`,
//! `Batch`, `Dotenv`, `Svelte`, `Astro`, `JSONC`, enhanced `C#`) plus live
//! Markdown highlighting, wired into `gpui-component`'s `InputHighlighter`.

use gpui_kit::component::input::{
    EditorState, FoldRange, HighlightStyleResolver, InputEdit, InputHighlighter,
    InputHighlighterFactory, Rope,
};
use gpui_kit::{
    Context, FontStyle, FontWeight, HighlightStyle, Hsla, SharedString, UnderlineStyle, Window, rgb,
};
use std::ops::Range;
use std::rc::Rc;

/// 15 semantic token highlight categories matching `code-presentation.css`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TokenKind {
    Keyword,
    Modifier,
    Type,
    Function,
    Variable,
    Property,
    String,
    Number,
    Comment,
    Annotation,
    Macro,
    Inserted,
    Deleted,
    Changed,
    Invalid,
}

impl TokenKind {
    pub fn highlight_name(self) -> &'static str {
        match self {
            Self::Keyword => "keyword",
            Self::Modifier => "keyword",
            Self::Type => "type",
            Self::Function => "function",
            Self::Variable => "variable",
            Self::Property => "property",
            Self::String => "string",
            Self::Number => "number",
            Self::Comment => "comment",
            Self::Annotation => "attribute",
            Self::Macro => "function.macro",
            Self::Inserted => "diff.plus",
            Self::Deleted => "diff.minus",
            Self::Changed => "diff.delta",
            Self::Invalid => "error",
        }
    }

    pub fn color(self, is_dark: bool) -> Hsla {
        let hex = if is_dark {
            match self {
                Self::Keyword => 0xd798c6,
                Self::Modifier => 0xe891bd,
                Self::Type => 0x7fbfdf,
                Self::Function => 0xe5c07b,
                Self::Variable => 0xc2a7ec,
                Self::Property => 0xb5c5ec,
                Self::String => 0xa8c97b,
                Self::Number => 0xe8b86e,
                Self::Comment => 0xa4a098,
                Self::Annotation => 0xd6bc80,
                Self::Macro => 0x76c7ba,
                Self::Inserted => 0xa8c97b,
                Self::Deleted => 0xef4444,
                Self::Changed => 0xe5c07b,
                Self::Invalid => 0xef4444,
            }
        } else {
            match self {
                Self::Keyword => 0x8a286b,
                Self::Modifier => 0x813994,
                Self::Type => 0x185c88,
                Self::Function => 0x795514,
                Self::Variable => 0x6b3999,
                Self::Property => 0x355b96,
                Self::String => 0x3b6622,
                Self::Number => 0x8f540f,
                Self::Comment => 0x6d6a65,
                Self::Annotation => 0x806015,
                Self::Macro => 0x17695e,
                Self::Inserted => 0x3b6622,
                Self::Deleted => 0xcf4b30,
                Self::Changed => 0x795514,
                Self::Invalid => 0xcf4b30,
            }
        };
        rgb(hex).into()
    }

    pub fn highlight_style(self, is_dark: bool) -> HighlightStyle {
        let mut style = HighlightStyle {
            color: Some(self.color(is_dark)),
            ..Default::default()
        };
        if self == Self::Comment {
            style.font_style = Some(FontStyle::Italic);
        }
        if self == Self::Invalid {
            style.underline = Some(UnderlineStyle {
                color: Some(self.color(is_dark)),
                thickness: gpui_kit::px(1.0),
                wavy: true,
            });
        }
        style
    }
}

/// Custom lightweight stream grammars not natively covered or refined over syntect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CustomGrammarKind {
    CSharp,
    Hlsl,
    Glsl,
    Wgsl,
    Zig,
    GdScript,
    Elixir,
    GraphQl,
    Terraform,
    Nix,
    Prisma,
    Solidity,
    Makefile,
    Batch,
    Dotenv,
}

struct SimpleGrammarSpec {
    keywords: &'static [&'static str],
    modifiers: &'static [&'static str],
    types: &'static [&'static str],
    atoms: &'static [&'static str],
    builtins: &'static [&'static str],
    line_comment: Option<&'static str>,
    block_comment: Option<(&'static str, &'static str)>,
    hash_comment: bool,
    semicolon_comment: bool,
    at_annotation: bool,
    hash_macro: bool,
    single_quote_strings: bool,
    backtick_strings: bool,
    case_insensitive: bool,
}

impl CustomGrammarKind {
    fn spec(self) -> SimpleGrammarSpec {
        match self {
            Self::CSharp => SimpleGrammarSpec {
                keywords: &[
                    "using",
                    "namespace",
                    "class",
                    "struct",
                    "interface",
                    "enum",
                    "record",
                    "delegate",
                    "event",
                    "if",
                    "else",
                    "for",
                    "foreach",
                    "while",
                    "do",
                    "switch",
                    "case",
                    "default",
                    "break",
                    "continue",
                    "return",
                    "yield",
                    "throw",
                    "try",
                    "catch",
                    "finally",
                    "new",
                    "typeof",
                    "sizeof",
                    "nameof",
                    "is",
                    "as",
                    "await",
                    "lock",
                    "checked",
                    "unchecked",
                    "fixed",
                    "operator",
                    "get",
                    "set",
                    "init",
                    "where",
                    "select",
                    "from",
                    "var",
                    "this",
                    "base",
                ],
                modifiers: &[
                    "public",
                    "private",
                    "protected",
                    "internal",
                    "static",
                    "readonly",
                    "const",
                    "abstract",
                    "sealed",
                    "override",
                    "virtual",
                    "partial",
                    "async",
                    "extern",
                    "unsafe",
                    "volatile",
                    "required",
                    "file",
                    "scoped",
                    "ref",
                    "out",
                    "in",
                    "params",
                ],
                types: &[
                    "void",
                    "bool",
                    "byte",
                    "sbyte",
                    "char",
                    "decimal",
                    "double",
                    "float",
                    "int",
                    "uint",
                    "nint",
                    "nuint",
                    "long",
                    "ulong",
                    "short",
                    "ushort",
                    "object",
                    "string",
                    "dynamic",
                    "Array",
                    "List",
                    "Dictionary",
                    "HashSet",
                    "IEnumerable",
                    "IEnumerator",
                    "IDisposable",
                    "Exception",
                    "Action",
                    "Func",
                    "Task",
                    "ValueTask",
                ],
                atoms: &["true", "false", "null"],
                builtins: &[],
                line_comment: Some("//"),
                block_comment: Some(("/*", "*/")),
                hash_comment: false,
                semicolon_comment: false,
                at_annotation: false,
                hash_macro: true,
                single_quote_strings: true,
                backtick_strings: false,
                case_insensitive: false,
            },
            Self::Hlsl => SimpleGrammarSpec {
                keywords: &[
                    "if",
                    "else",
                    "for",
                    "while",
                    "do",
                    "switch",
                    "case",
                    "default",
                    "break",
                    "continue",
                    "return",
                    "discard",
                    "struct",
                    "cbuffer",
                    "tbuffer",
                    "register",
                    "packoffset",
                    "technique",
                    "pass",
                    "Shader",
                    "Properties",
                    "SubShader",
                    "Pass",
                    "Tags",
                    "HLSLPROGRAM",
                    "ENDHLSL",
                    "CGPROGRAM",
                    "ENDCG",
                    "HLSLINCLUDE",
                    "CGINCLUDE",
                    "Fallback",
                    "Cull",
                    "ZWrite",
                    "ZTest",
                    "Blend",
                ],
                modifiers: &[
                    "in",
                    "out",
                    "inout",
                    "uniform",
                    "const",
                    "static",
                    "extern",
                    "shared",
                    "groupshared",
                    "volatile",
                    "inline",
                    "precise",
                    "nointerpolation",
                    "linear",
                    "centroid",
                    "noperspective",
                    "sample",
                ],
                types: &[
                    "void",
                    "bool",
                    "int",
                    "uint",
                    "dword",
                    "half",
                    "float",
                    "double",
                    "min16float",
                    "float2",
                    "float3",
                    "float4",
                    "float2x2",
                    "float3x3",
                    "float4x4",
                    "half2",
                    "half3",
                    "half4",
                    "int2",
                    "int3",
                    "int4",
                    "uint2",
                    "uint3",
                    "uint4",
                    "Texture2D",
                    "Texture3D",
                    "TextureCube",
                    "SamplerState",
                    "RWTexture2D",
                    "StructuredBuffer",
                    "RWStructuredBuffer",
                    "sampler2D",
                    "samplerCUBE",
                    "fixed",
                    "fixed2",
                    "fixed3",
                    "fixed4",
                ],
                atoms: &["true", "false"],
                builtins: &[
                    "mul",
                    "dot",
                    "cross",
                    "normalize",
                    "length",
                    "distance",
                    "lerp",
                    "saturate",
                    "clamp",
                    "step",
                    "smoothstep",
                    "pow",
                    "sqrt",
                    "rsqrt",
                    "abs",
                    "sin",
                    "cos",
                    "tan",
                    "min",
                    "max",
                    "frac",
                    "floor",
                    "ceil",
                    "round",
                    "reflect",
                    "refract",
                    "tex2D",
                    "SAMPLE_TEXTURE2D",
                ],
                line_comment: Some("//"),
                block_comment: Some(("/*", "*/")),
                hash_comment: false,
                semicolon_comment: false,
                at_annotation: false,
                hash_macro: true,
                single_quote_strings: false,
                backtick_strings: false,
                case_insensitive: false,
            },
            Self::Glsl => SimpleGrammarSpec {
                keywords: &[
                    "if",
                    "else",
                    "for",
                    "while",
                    "do",
                    "switch",
                    "case",
                    "default",
                    "break",
                    "continue",
                    "return",
                    "discard",
                    "struct",
                    "layout",
                    "precision",
                    "highp",
                    "mediump",
                    "lowp",
                ],
                modifiers: &[
                    "attribute",
                    "const",
                    "uniform",
                    "varying",
                    "buffer",
                    "shared",
                    "coherent",
                    "volatile",
                    "restrict",
                    "readonly",
                    "writeonly",
                    "in",
                    "out",
                    "inout",
                    "flat",
                    "smooth",
                    "noperspective",
                ],
                types: &[
                    "void",
                    "bool",
                    "int",
                    "uint",
                    "float",
                    "double",
                    "vec2",
                    "vec3",
                    "vec4",
                    "dvec2",
                    "dvec3",
                    "dvec4",
                    "bvec2",
                    "bvec3",
                    "bvec4",
                    "ivec2",
                    "ivec3",
                    "ivec4",
                    "uvec2",
                    "uvec3",
                    "uvec4",
                    "mat2",
                    "mat3",
                    "mat4",
                    "sampler2D",
                    "sampler3D",
                    "samplerCube",
                    "sampler2DShadow",
                ],
                atoms: &["true", "false"],
                builtins: &[
                    "gl_Position",
                    "gl_FragColor",
                    "gl_FragCoord",
                    "texture",
                    "texture2D",
                    "mix",
                    "clamp",
                    "dot",
                    "cross",
                    "normalize",
                    "length",
                    "distance",
                    "reflect",
                    "refract",
                    "smoothstep",
                    "step",
                ],
                line_comment: Some("//"),
                block_comment: Some(("/*", "*/")),
                hash_comment: false,
                semicolon_comment: false,
                at_annotation: false,
                hash_macro: true,
                single_quote_strings: false,
                backtick_strings: false,
                case_insensitive: false,
            },
            Self::Wgsl => SimpleGrammarSpec {
                keywords: &[
                    "fn", "let", "var", "const", "override", "struct", "alias", "return", "if",
                    "else", "switch", "case", "default", "loop", "for", "while", "break",
                    "continue", "discard", "enable",
                ],
                modifiers: &[
                    "uniform",
                    "storage",
                    "workgroup",
                    "private",
                    "function",
                    "read",
                    "write",
                    "read_write",
                ],
                types: &[
                    "bool",
                    "i32",
                    "u32",
                    "f32",
                    "f16",
                    "vec2",
                    "vec3",
                    "vec4",
                    "vec2f",
                    "vec3f",
                    "vec4f",
                    "vec2u",
                    "vec3u",
                    "vec4u",
                    "vec2i",
                    "vec3i",
                    "vec4i",
                    "mat2x2",
                    "mat3x3",
                    "mat4x4",
                    "mat4x4f",
                    "array",
                    "atomic",
                    "ptr",
                    "sampler",
                    "texture_2d",
                    "texture_storage_2d",
                ],
                atoms: &["true", "false"],
                builtins: &[],
                line_comment: Some("//"),
                block_comment: Some(("/*", "*/")),
                hash_comment: false,
                semicolon_comment: false,
                at_annotation: true,
                hash_macro: false,
                single_quote_strings: false,
                backtick_strings: false,
                case_insensitive: false,
            },
            Self::Zig => SimpleGrammarSpec {
                keywords: &[
                    "const",
                    "var",
                    "fn",
                    "pub",
                    "return",
                    "if",
                    "else",
                    "switch",
                    "while",
                    "for",
                    "break",
                    "continue",
                    "defer",
                    "errdefer",
                    "try",
                    "catch",
                    "orelse",
                    "struct",
                    "enum",
                    "union",
                    "error",
                    "test",
                    "comptime",
                    "inline",
                    "extern",
                    "export",
                    "packed",
                    "and",
                    "or",
                    "unreachable",
                ],
                modifiers: &[
                    "pub",
                    "const",
                    "comptime",
                    "inline",
                    "extern",
                    "export",
                    "volatile",
                    "allowzero",
                    "noalias",
                    "async",
                    "await",
                    "suspend",
                    "resume",
                ],
                types: &[
                    "void",
                    "bool",
                    "noreturn",
                    "type",
                    "anyerror",
                    "anytype",
                    "comptime_int",
                    "comptime_float",
                    "i8",
                    "i16",
                    "i32",
                    "i64",
                    "i128",
                    "isize",
                    "u8",
                    "u16",
                    "u32",
                    "u64",
                    "u128",
                    "usize",
                    "f16",
                    "f32",
                    "f64",
                    "f80",
                    "f128",
                ],
                atoms: &["true", "false", "null", "undefined"],
                builtins: &[],
                line_comment: Some("//"),
                block_comment: None,
                hash_comment: false,
                semicolon_comment: false,
                at_annotation: true,
                hash_macro: false,
                single_quote_strings: true,
                backtick_strings: false,
                case_insensitive: false,
            },
            Self::GdScript => SimpleGrammarSpec {
                keywords: &[
                    "func",
                    "var",
                    "const",
                    "class",
                    "class_name",
                    "extends",
                    "signal",
                    "enum",
                    "static",
                    "return",
                    "if",
                    "elif",
                    "else",
                    "for",
                    "while",
                    "match",
                    "break",
                    "continue",
                    "pass",
                    "in",
                    "is",
                    "as",
                    "and",
                    "or",
                    "not",
                    "await",
                    "yield",
                    "self",
                    "super",
                    "preload",
                    "load",
                ],
                modifiers: &[],
                types: &[
                    "void",
                    "bool",
                    "int",
                    "float",
                    "String",
                    "Vector2",
                    "Vector2i",
                    "Vector3",
                    "Vector3i",
                    "Vector4",
                    "Color",
                    "Node",
                    "Node2D",
                    "Node3D",
                    "Control",
                    "Resource",
                    "Array",
                    "Dictionary",
                    "PackedScene",
                    "Transform2D",
                    "Transform3D",
                    "Quaternion",
                    "Rect2",
                    "Basis",
                    "Signal",
                    "Callable",
                ],
                atoms: &["true", "false", "null", "PI", "TAU", "INF", "NAN"],
                builtins: &[],
                line_comment: None,
                block_comment: None,
                hash_comment: true,
                semicolon_comment: false,
                at_annotation: true,
                hash_macro: false,
                single_quote_strings: true,
                backtick_strings: false,
                case_insensitive: false,
            },
            Self::Elixir => SimpleGrammarSpec {
                keywords: &[
                    "def",
                    "defp",
                    "defmodule",
                    "defmacro",
                    "defmacrop",
                    "defstruct",
                    "defprotocol",
                    "defimpl",
                    "do",
                    "end",
                    "fn",
                    "if",
                    "unless",
                    "else",
                    "case",
                    "cond",
                    "with",
                    "for",
                    "try",
                    "rescue",
                    "catch",
                    "after",
                    "raise",
                    "alias",
                    "import",
                    "require",
                    "use",
                    "receive",
                    "when",
                    "and",
                    "or",
                    "not",
                    "in",
                ],
                modifiers: &[],
                types: &[],
                atoms: &["true", "false", "nil"],
                builtins: &[],
                line_comment: None,
                block_comment: None,
                hash_comment: true,
                semicolon_comment: false,
                at_annotation: true,
                hash_macro: false,
                single_quote_strings: true,
                backtick_strings: false,
                case_insensitive: false,
            },
            Self::GraphQl => SimpleGrammarSpec {
                keywords: &[
                    "query",
                    "mutation",
                    "subscription",
                    "fragment",
                    "on",
                    "type",
                    "interface",
                    "union",
                    "enum",
                    "input",
                    "scalar",
                    "schema",
                    "extend",
                    "implements",
                    "directive",
                    "repeatable",
                ],
                modifiers: &[],
                types: &["ID", "String", "Int", "Float", "Boolean"],
                atoms: &["true", "false", "null"],
                builtins: &[],
                line_comment: None,
                block_comment: None,
                hash_comment: true,
                semicolon_comment: false,
                at_annotation: true,
                hash_macro: false,
                single_quote_strings: false,
                backtick_strings: false,
                case_insensitive: false,
            },
            Self::Terraform => SimpleGrammarSpec {
                keywords: &[
                    "resource",
                    "data",
                    "variable",
                    "output",
                    "locals",
                    "module",
                    "provider",
                    "terraform",
                    "backend",
                    "required_providers",
                    "lifecycle",
                    "dynamic",
                    "content",
                    "for_each",
                    "count",
                    "for",
                    "in",
                    "if",
                    "else",
                    "endif",
                ],
                modifiers: &[],
                types: &[
                    "string", "number", "bool", "list", "set", "map", "object", "tuple", "any",
                ],
                atoms: &["true", "false", "null"],
                builtins: &[],
                line_comment: Some("//"),
                block_comment: Some(("/*", "*/")),
                hash_comment: true,
                semicolon_comment: false,
                at_annotation: false,
                hash_macro: false,
                single_quote_strings: false,
                backtick_strings: false,
                case_insensitive: false,
            },
            Self::Nix => SimpleGrammarSpec {
                keywords: &[
                    "let", "in", "with", "rec", "inherit", "if", "then", "else", "assert", "or",
                    "import",
                ],
                modifiers: &[],
                types: &[],
                atoms: &["true", "false", "null"],
                builtins: &[
                    "builtins",
                    "derivation",
                    "fetchurl",
                    "fetchGit",
                    "map",
                    "filter",
                    "foldl",
                    "toString",
                ],
                line_comment: None,
                block_comment: Some(("/*", "*/")),
                hash_comment: true,
                semicolon_comment: false,
                at_annotation: false,
                hash_macro: false,
                single_quote_strings: false,
                backtick_strings: false,
                case_insensitive: false,
            },
            Self::Prisma => SimpleGrammarSpec {
                keywords: &["datasource", "generator", "model", "enum", "type", "view"],
                modifiers: &[],
                types: &[
                    "String", "Boolean", "Int", "BigInt", "Float", "Decimal", "DateTime", "Json",
                    "Bytes",
                ],
                atoms: &["true", "false", "null"],
                builtins: &[],
                line_comment: Some("//"),
                block_comment: None,
                hash_comment: false,
                semicolon_comment: false,
                at_annotation: true,
                hash_macro: false,
                single_quote_strings: false,
                backtick_strings: false,
                case_insensitive: false,
            },
            Self::Solidity => SimpleGrammarSpec {
                keywords: &[
                    "pragma",
                    "solidity",
                    "import",
                    "contract",
                    "interface",
                    "library",
                    "abstract",
                    "is",
                    "struct",
                    "enum",
                    "event",
                    "error",
                    "modifier",
                    "function",
                    "constructor",
                    "fallback",
                    "receive",
                    "returns",
                    "return",
                    "if",
                    "else",
                    "for",
                    "while",
                    "do",
                    "break",
                    "continue",
                    "emit",
                    "revert",
                    "require",
                    "assert",
                    "new",
                    "delete",
                    "mapping",
                    "using",
                    "try",
                    "catch",
                ],
                modifiers: &[
                    "public",
                    "private",
                    "internal",
                    "external",
                    "pure",
                    "view",
                    "payable",
                    "memory",
                    "storage",
                    "calldata",
                    "constant",
                    "immutable",
                    "virtual",
                    "override",
                    "indexed",
                ],
                types: &[
                    "bool", "string", "bytes", "address", "uint", "int", "uint8", "uint16",
                    "uint32", "uint64", "uint128", "uint256", "int8", "int16", "int32", "int64",
                    "int128", "int256", "bytes32",
                ],
                atoms: &["true", "false"],
                builtins: &[],
                line_comment: Some("//"),
                block_comment: Some(("/*", "*/")),
                hash_comment: false,
                semicolon_comment: false,
                at_annotation: false,
                hash_macro: false,
                single_quote_strings: true,
                backtick_strings: false,
                case_insensitive: false,
            },
            Self::Makefile => SimpleGrammarSpec {
                keywords: &[
                    "ifeq", "ifneq", "ifdef", "ifndef", "else", "endif", "include", "define",
                    "endef", "export", "unexport", "override", "vpath", "phony", "PHONY", "set",
                    "alias",
                ],
                modifiers: &[],
                types: &[],
                atoms: &[],
                builtins: &[
                    "shell", "wildcard", "patsubst", "subst", "dir", "notdir", "basename",
                    "foreach", "call", "eval",
                ],
                line_comment: None,
                block_comment: None,
                hash_comment: true,
                semicolon_comment: false,
                at_annotation: false,
                hash_macro: false,
                single_quote_strings: true,
                backtick_strings: false,
                case_insensitive: false,
            },
            Self::Batch => SimpleGrammarSpec {
                keywords: &[
                    "echo",
                    "off",
                    "on",
                    "set",
                    "setlocal",
                    "endlocal",
                    "if",
                    "else",
                    "not",
                    "exist",
                    "defined",
                    "for",
                    "in",
                    "do",
                    "goto",
                    "call",
                    "exit",
                    "pause",
                    "rem",
                    "cd",
                    "dir",
                    "copy",
                    "move",
                    "del",
                    "mkdir",
                    "rmdir",
                    "start",
                    "cls",
                    "title",
                    "shift",
                    "errorlevel",
                ],
                modifiers: &[],
                types: &[],
                atoms: &[],
                builtins: &[],
                line_comment: Some("::"),
                block_comment: None,
                hash_comment: false,
                semicolon_comment: false,
                at_annotation: false,
                hash_macro: false,
                single_quote_strings: false,
                backtick_strings: false,
                case_insensitive: true,
            },
            Self::Dotenv => SimpleGrammarSpec {
                keywords: &["export", "root"],
                modifiers: &[],
                types: &[],
                atoms: &["true", "false", "unset", "lf", "crlf", "space", "tab"],
                builtins: &[],
                line_comment: None,
                block_comment: None,
                hash_comment: true,
                semicolon_comment: true,
                at_annotation: false,
                hash_macro: false,
                single_quote_strings: true,
                backtick_strings: false,
                case_insensitive: false,
            },
        }
    }
}

/// Resolve a file path (extension or special filename) into a canonical language token.
/// Covers all 94 canonical `FILE_CAPABILITIES` extensions plus Unity/.NET/shader/config extensions.
pub fn resolve_language_for_path(path: &str) -> &'static str {
    let file_name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let lower_name = file_name.to_ascii_lowercase();

    if lower_name == "cmakelists.txt" {
        return "cmake";
    }
    if lower_name == "dockerfile" || lower_name.starts_with("dockerfile.") {
        return "dockerfile";
    }
    if matches!(lower_name.as_str(), "makefile" | "gnumakefile" | "justfile") {
        return "makefile";
    }
    if matches!(
        lower_name.as_str(),
        "gemfile" | "rakefile" | "podfile" | "vagrantfile"
    ) {
        return "ruby";
    }
    if lower_name == "jenkinsfile" {
        return "groovy";
    }
    if lower_name == ".env"
        || lower_name.starts_with(".env.")
        || matches!(
            lower_name.as_str(),
            ".gitignore" | ".dockerignore" | ".editorconfig" | ".gitattributes"
        )
    {
        return "dotenv";
    }

    let ext = std::path::Path::new(file_name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    resolve_language_for_fence(&ext)
}

/// Resolve a fenced code block language tag or lowercased extension into a canonical grammar token.
pub fn resolve_language_for_fence(tag: &str) -> &'static str {
    match tag.trim().to_ascii_lowercase().as_str() {
        "md" | "markdown" => "markdown",
        "cs" | "csharp" | "c#" => "csharp",
        "json" => "json",
        "jsonc" | "asmdef" | "asmref" => "jsonc",
        "toml" => "toml",
        "yaml" | "yml" | "unity" | "prefab" | "mat" | "asset" | "meta" | "anim" | "controller" => {
            "yaml"
        }
        "xml" | "csproj" | "fsproj" | "vbproj" | "props" | "targets" | "xaml" | "uxml"
        | "plist" | "manifest" | "resx" | "svg" => "xml",
        "html" | "htm" => "html",
        "svelte" => "svelte",
        "astro" => "astro",
        "vue" => "html",
        "js" | "mjs" | "cjs" | "javascript" => "javascript",
        "jsx" => "jsx",
        "ts" | "mts" | "cts" | "typescript" => "typescript",
        "tsx" => "tsx",
        "css" | "uss" => "css",
        "scss" => "scss",
        "sass" => "sass",
        "less" => "less",
        "rs" | "rust" => "rust",
        "py" | "python" => "python",
        "java" => "java",
        "kt" | "kts" | "kotlin" => "kotlin",
        "swift" => "swift",
        "dart" => "dart",
        "c" | "h" => "c",
        "cpp" | "c++" | "cc" | "cxx" | "hpp" | "hh" => "cpp",
        "go" | "golang" => "go",
        "rb" | "ruby" => "ruby",
        "php" => "php",
        "lua" => "lua",
        "r" => "r",
        "scala" => "scala",
        "hs" | "haskell" => "haskell",
        "ex" | "exs" | "elixir" => "elixir",
        "zig" | "zon" => "zig",
        "gd" | "gdscript" => "gdscript",
        "hlsl" | "hlsli" | "shader" | "shaderlab" | "cg" | "cginc" | "fx" | "compute" => "hlsl",
        "glsl" | "vert" | "frag" | "comp" | "geom" | "tesc" | "tese" | "vs" | "fs" => "glsl",
        "wgsl" => "wgsl",
        "graphql" | "gql" => "graphql",
        "tf" | "tfvars" | "hcl" | "terraform" => "terraform",
        "nix" => "nix",
        "prisma" => "prisma",
        "sol" | "solidity" => "solidity",
        "sh" | "bash" | "zsh" | "fish" | "shell" | "shellscript" | "bashrc" | "zshrc" => "bash",
        "ps1" | "psm1" | "psd1" | "pwsh" | "powershell" => "powershell",
        "bat" | "cmd" | "batch" | "dos" => "batch",
        "sql" => "sql",
        "diff" | "patch" => "diff",
        "proto" | "protobuf" => "proto",
        "cmake" => "cmake",
        "mk" | "mak" | "make" | "makefile" | "just" | "justfile" => "makefile",
        "env" | "dotenv" | "gitignore" | "dockerignore" | "editorconfig" | "gitattributes" => {
            "dotenv"
        }
        "ini" | "cfg" | "conf" => "ini",
        "dockerfile" => "dockerfile",
        "groovy" => "groovy",
        _ => "text",
    }
}

/// Map canonical language or alias to custom grammar when our specialized lexer applies.
pub fn custom_grammar_for_language(lang: &str) -> Option<CustomGrammarKind> {
    match resolve_language_for_fence(lang) {
        "csharp" => Some(CustomGrammarKind::CSharp),
        "hlsl" => Some(CustomGrammarKind::Hlsl),
        "glsl" => Some(CustomGrammarKind::Glsl),
        "wgsl" => Some(CustomGrammarKind::Wgsl),
        "zig" => Some(CustomGrammarKind::Zig),
        "gdscript" => Some(CustomGrammarKind::GdScript),
        "elixir" => Some(CustomGrammarKind::Elixir),
        "graphql" => Some(CustomGrammarKind::GraphQl),
        "terraform" => Some(CustomGrammarKind::Terraform),
        "nix" => Some(CustomGrammarKind::Nix),
        "prisma" => Some(CustomGrammarKind::Prisma),
        "solidity" => Some(CustomGrammarKind::Solidity),
        "makefile" => Some(CustomGrammarKind::Makefile),
        "batch" => Some(CustomGrammarKind::Batch),
        "dotenv" => Some(CustomGrammarKind::Dotenv),
        _ => None,
    }
}

/// Map `Svelte`, `Astro`, `JSONC`, and other languages onto syntect's token names.
pub fn syntect_language_token(lang: &str) -> &'static str {
    match resolve_language_for_fence(lang) {
        "svelte" | "astro" => "html",
        "jsonc" => "javascript",
        "text" => "plaintext",
        other => other,
    }
}

/// Exact 35-alias display name map from `CodeLanguageWidget` (`code-block-widget.ts`).
pub fn format_code_language_label(language: &str) -> String {
    let trimmed = language.trim();
    match trimmed.to_ascii_lowercase().as_str() {
        "cpp" | "c++" | "cxx" | "cc" => "C++".into(),
        "csharp" | "c#" | "cs" => "C#".into(),
        "c" => "C".into(),
        "json" => "JSON".into(),
        "jsonc" => "JSONC".into(),
        "text" | "txt" | "plaintext" | "plain" | "" => "Text".into(),
        "js" | "javascript" => "JavaScript".into(),
        "jsx" => "JSX".into(),
        "ts" | "typescript" => "TypeScript".into(),
        "tsx" => "TSX".into(),
        "py" | "python" => "Python".into(),
        "rs" | "rust" => "Rust".into(),
        "html" => "HTML".into(),
        "css" => "CSS".into(),
        "sql" => "SQL".into(),
        "yaml" | "yml" => "YAML".into(),
        "sh" | "shell" => "Shell".into(),
        "bash" => "Bash".into(),
        "md" | "markdown" => "Markdown".into(),
        "java" => "Java".into(),
        "go" => "Go".into(),
        _ => trimmed.to_string(),
    }
}

/// Tokenize text using a `CustomGrammarKind` stream lexer, returning ordered non-overlapping spans.
pub fn tokenize_custom_grammar(
    kind: CustomGrammarKind,
    text: &str,
) -> Vec<(Range<usize>, TokenKind)> {
    let spec = kind.spec();
    let mut tokens = Vec::new();
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut in_block_comment = false;

    let matches_word = |list: &[&str], word: &str| -> bool {
        if spec.case_insensitive {
            list.iter().any(|k| k.eq_ignore_ascii_case(word))
        } else {
            list.contains(&word)
        }
    };

    while i < len {
        if in_block_comment {
            let start = i;
            if let Some((_, end_delim)) = spec.block_comment {
                if let Some(pos) = text[i..].find(end_delim) {
                    i += pos + end_delim.len();
                    in_block_comment = false;
                } else {
                    i = len;
                }
            } else {
                i = len;
                in_block_comment = false;
            }
            tokens.push((start..i, TokenKind::Comment));
            continue;
        }

        if bytes[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }

        if let Some((start_delim, end_delim)) = spec.block_comment
            && text[i..].starts_with(start_delim)
        {
            let start = i;
            i += start_delim.len();
            if let Some(pos) = text[i..].find(end_delim) {
                i += pos + end_delim.len();
            } else {
                in_block_comment = true;
                i = len;
            }
            tokens.push((start..i, TokenKind::Comment));
            continue;
        }

        if let Some(line_comment) = spec.line_comment
            && text[i..].starts_with(line_comment)
        {
            let start = i;
            let end = text[i..].find('\n').map(|p| i + p).unwrap_or(len);
            tokens.push((start..end, TokenKind::Comment));
            i = end;
            continue;
        }

        if spec.hash_comment && bytes[i] == b'#' {
            let start = i;
            let end = text[i..].find('\n').map(|p| i + p).unwrap_or(len);
            tokens.push((start..end, TokenKind::Comment));
            i = end;
            continue;
        }

        if spec.semicolon_comment && bytes[i] == b';' {
            let start = i;
            let end = text[i..].find('\n').map(|p| i + p).unwrap_or(len);
            tokens.push((start..end, TokenKind::Comment));
            i = end;
            continue;
        }

        // `#macro` at start of line (or after indentation)
        if spec.hash_macro && bytes[i] == b'#' {
            let line_start = text[..i].rfind('\n').map(|p| p + 1).unwrap_or(0);
            if text[line_start..i].bytes().all(|b| b == b' ' || b == b'\t') {
                let start = i;
                i += 1;
                while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                if i > start + 1 {
                    tokens.push((start..i, TokenKind::Macro));
                    continue;
                }
                i = start;
            }
        }

        // `@annotation` / `@@annotation`
        if spec.at_annotation && bytes[i] == b'@' {
            let start = i;
            while i < len && bytes[i] == b'@' {
                i += 1;
            }
            if i < len && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
                while i < len
                    && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'.')
                {
                    i += 1;
                }
                tokens.push((start..i, TokenKind::Annotation));
                continue;
            }
            i = start + 1;
            continue;
        }

        // Strings
        if bytes[i] == b'"'
            || (spec.single_quote_strings && bytes[i] == b'\'')
            || (spec.backtick_strings && bytes[i] == b'`')
        {
            let start = i;
            let quote = bytes[i];
            i += 1;
            let mut escaped = false;
            while i < len && bytes[i] != b'\n' {
                let b = bytes[i];
                i += 1;
                if escaped {
                    escaped = false;
                } else if b == b'\\' {
                    escaped = true;
                } else if b == quote {
                    break;
                }
            }
            tokens.push((start..i, TokenKind::String));
            continue;
        }

        // Numbers (hex/oct/bin/decimal/float)
        if bytes[i].is_ascii_digit() {
            let start = i;
            if bytes[i] == b'0'
                && i + 1 < len
                && matches!(bytes[i + 1], b'x' | b'X' | b'o' | b'O' | b'b' | b'B')
            {
                i += 2;
                while i < len && (bytes[i].is_ascii_hexdigit() || bytes[i] == b'_') {
                    i += 1;
                }
            } else {
                while i < len && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
                    i += 1;
                }
                if i + 1 < len && bytes[i] == b'.' && bytes[i + 1].is_ascii_digit() {
                    i += 1;
                    while i < len && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
                        i += 1;
                    }
                }
                if i < len && matches!(bytes[i], b'e' | b'E') {
                    i += 1;
                    if i < len && matches!(bytes[i], b'+' | b'-') {
                        i += 1;
                    }
                    while i < len && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                if i < len
                    && matches!(
                        bytes[i],
                        b'f' | b'F' | b'u' | b'U' | b'l' | b'L' | b'h' | b'H'
                    )
                {
                    i += 1;
                }
            }
            tokens.push((start..i, TokenKind::Number));
            continue;
        }

        // Identifiers
        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
            let start = i;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &text[start..i];
            let line_start = text[..start].rfind('\n').map(|p| p + 1).unwrap_or(0);
            let before = &text[line_start..start];
            let after = &text[i..];

            let token_kind = if matches_word(spec.modifiers, word) {
                TokenKind::Modifier
            } else if matches_word(spec.keywords, word) {
                TokenKind::Keyword
            } else if matches_word(spec.types, word) {
                TokenKind::Type
            } else if matches_word(spec.atoms, word) {
                TokenKind::Number
            } else if matches_word(spec.builtins, word) {
                TokenKind::Function
            } else if kind == CustomGrammarKind::CSharp
                && before.trim_start().starts_with('[')
                && !before.contains(']')
            {
                TokenKind::Annotation
            } else if after.trim_start_matches([' ', '\t']).starts_with('(') {
                TokenKind::Function
            } else if before.trim_end_matches([' ', '\t']).ends_with('.') {
                TokenKind::Property
            } else if word.bytes().next().is_some_and(|b| b.is_ascii_uppercase()) {
                TokenKind::Type
            } else {
                TokenKind::Variable
            };
            tokens.push((start..i, token_kind));
            continue;
        }

        // Advance one UTF-8 character safely
        i += text[i..].chars().next().map(char::len_utf8).unwrap_or(1);
    }

    tokens
}

/// Custom `InputHighlighter` bridging our 17 custom stream grammars into `gpui-component`'s `Editor`.
pub struct CustomStreamInputHighlighter {
    language: SharedString,
    kind: CustomGrammarKind,
    tokens: Vec<(Range<usize>, TokenKind)>,
}

impl CustomStreamInputHighlighter {
    pub fn new(language: impl Into<SharedString>, kind: CustomGrammarKind) -> Self {
        Self {
            language: language.into(),
            kind,
            tokens: Vec::new(),
        }
    }
}

impl InputHighlighter for CustomStreamInputHighlighter {
    fn language(&self) -> SharedString {
        self.language.clone()
    }

    fn update(
        &mut self,
        _edit: Option<InputEdit>,
        text: &Rope,
        _folding: bool,
        _window: &mut Window,
        _cx: &mut Context<EditorState>,
    ) {
        let source = text.to_string();
        self.tokens = tokenize_custom_grammar(self.kind, &source);
    }

    fn styles(
        &self,
        range: &Range<usize>,
        resolver: &dyn HighlightStyleResolver,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        let mut out = Vec::new();
        let mut cursor = range.start;
        for (tok_range, kind) in &self.tokens {
            if tok_range.end <= range.start {
                continue;
            }
            if tok_range.start >= range.end {
                break;
            }
            let s = tok_range.start.max(range.start);
            let e = tok_range.end.min(range.end);
            if s > cursor {
                out.push((cursor..s, HighlightStyle::default()));
            }
            let style = resolver
                .style(kind.highlight_name())
                .unwrap_or_else(|| kind.highlight_style(true));
            out.push((s..e, style));
            cursor = e;
        }
        if cursor < range.end {
            out.push((cursor..range.end, HighlightStyle::default()));
        }
        out
    }

    fn fold_ranges(&self, _text: &Rope) -> Vec<FoldRange> {
        Vec::new()
    }
}

/// Live Markdown highlighter for `gpui-component`'s `EditorState` (used in Source mode
/// and active-block Write mode).
pub struct MarkdownInputHighlighter {
    spans: Vec<(Range<usize>, HighlightStyle)>,
}

impl MarkdownInputHighlighter {
    pub fn new() -> Self {
        Self { spans: Vec::new() }
    }
}

impl Default for MarkdownInputHighlighter {
    fn default() -> Self {
        Self::new()
    }
}

impl InputHighlighter for MarkdownInputHighlighter {
    fn language(&self) -> SharedString {
        SharedString::new_static("markdown")
    }

    fn update(
        &mut self,
        _edit: Option<InputEdit>,
        text: &Rope,
        _folding: bool,
        _window: &mut Window,
        _cx: &mut Context<EditorState>,
    ) {
        let source = text.to_string();
        self.spans = highlight_markdown_source(&source, true);
    }

    fn styles(
        &self,
        range: &Range<usize>,
        _resolver: &dyn HighlightStyleResolver,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        let mut out = Vec::new();
        let mut cursor = range.start;
        for (span, style) in &self.spans {
            if span.end <= range.start {
                continue;
            }
            if span.start >= range.end {
                break;
            }
            let s = span.start.max(range.start);
            let e = span.end.min(range.end);
            if s > cursor {
                out.push((cursor..s, HighlightStyle::default()));
            }
            out.push((s..e, *style));
            cursor = e;
        }
        if cursor < range.end {
            out.push((cursor..range.end, HighlightStyle::default()));
        }
        out
    }

    fn fold_ranges(&self, _text: &Rope) -> Vec<FoldRange> {
        Vec::new()
    }
}

/// Highlight Markdown structure & inline formatting for Source / active-block Write mode.
pub fn highlight_markdown_source(
    source: &str,
    is_dark: bool,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut spans = Vec::new();
    let heading_color: Hsla = rgb(if is_dark { 0xe5c07b } else { 0x8a286b }).into();
    let muted_color: Hsla = rgb(if is_dark { 0x8b8780 } else { 0x706b64 }).into();
    let code_color: Hsla = rgb(if is_dark { 0xa8c97b } else { 0x3b6622 }).into();
    let link_color: Hsla = rgb(if is_dark { 0x7fbfdf } else { 0x185c88 }).into();

    let mut offset = 0usize;
    let mut in_fence = false;
    let mut fence_char = '`';
    let mut fence_len = 3usize;
    let mut fence_lang: Option<CustomGrammarKind> = None;

    for raw_line in source.split_inclusive('\n') {
        let line_len = raw_line.len();
        let line = raw_line.trim_end_matches(['\r', '\n']);
        let line_end = offset + line.len();

        let trimmed = line.trim_start();
        if !in_fence && (trimmed.starts_with("```") || trimmed.starts_with("~~~")) {
            let fc = trimmed.chars().next().unwrap_or('`');
            let fl = trimmed.chars().take_while(|&c| c == fc).count();
            if fl >= 3 {
                in_fence = true;
                fence_char = fc;
                fence_len = fl;
                let info = trimmed[fl..].split_whitespace().next().unwrap_or("");
                fence_lang = custom_grammar_for_language(info);
                spans.push((
                    offset..line_end,
                    HighlightStyle {
                        color: Some(muted_color),
                        ..Default::default()
                    },
                ));
                offset += line_len;
                continue;
            }
        } else if in_fence {
            if trimmed.starts_with(fence_char)
                && trimmed.chars().take_while(|&c| c == fence_char).count() >= fence_len
                && trimmed.trim_start_matches(fence_char).trim().is_empty()
            {
                in_fence = false;
                fence_lang = None;
                spans.push((
                    offset..line_end,
                    HighlightStyle {
                        color: Some(muted_color),
                        ..Default::default()
                    },
                ));
            } else if let Some(kind) = fence_lang {
                for (r, tk) in tokenize_custom_grammar(kind, line) {
                    spans.push((
                        (offset + r.start)..(offset + r.end),
                        tk.highlight_style(is_dark),
                    ));
                }
            } else if !line.is_empty() {
                spans.push((
                    offset..line_end,
                    HighlightStyle {
                        color: Some(code_color),
                        ..Default::default()
                    },
                ));
            }
            offset += line_len;
            continue;
        }

        // ATX Headings (`>= SemiBold` weight!)
        if line.starts_with('#') {
            let hashes = line.bytes().take_while(|&b| b == b'#').count();
            if (1..=6).contains(&hashes)
                && (line.len() == hashes || matches!(line.as_bytes()[hashes], b' ' | b'\t'))
            {
                let weight = match hashes {
                    1 => FontWeight::EXTRA_BOLD,
                    2 => FontWeight::BOLD,
                    _ => FontWeight::SEMIBOLD,
                };
                spans.push((
                    offset..line_end,
                    HighlightStyle {
                        color: Some(heading_color),
                        font_weight: Some(weight),
                        ..Default::default()
                    },
                ));
                offset += line_len;
                continue;
            }
        }

        // Blockquotes
        if trimmed.starts_with('>') {
            spans.push((
                offset..line_end,
                HighlightStyle {
                    color: Some(muted_color),
                    font_style: Some(FontStyle::Italic),
                    ..Default::default()
                },
            ));
            offset += line_len;
            continue;
        }

        // Inline spans on ordinary lines: inline code, bold, italic, strike, wikilinks
        collect_inline_markdown_styles(line, offset, code_color, link_color, &mut spans);

        offset += line_len;
    }

    // Ensure strictly ordered non-overlapping spans
    spans.sort_by_key(|(r, _)| (r.start, r.end));
    let mut merged: Vec<(Range<usize>, HighlightStyle)> = Vec::with_capacity(spans.len());
    for (r, st) in spans {
        if r.is_empty() {
            continue;
        }
        if let Some((last, _)) = merged.last()
            && r.start < last.end
        {
            continue;
        }
        merged.push((r, st));
    }
    merged
}

fn collect_inline_markdown_styles(
    line: &str,
    base: usize,
    code_color: Hsla,
    link_color: Hsla,
    out: &mut Vec<(Range<usize>, HighlightStyle)>,
) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        // Inline code
        if bytes[i] == b'`' {
            let start = i;
            let ticks = line[i..].bytes().take_while(|&b| b == b'`').count();
            if let Some(rel_end) = line[i + ticks..].find(&"`".repeat(ticks)) {
                let end = i + ticks + rel_end + ticks;
                out.push((
                    (base + start)..(base + end),
                    HighlightStyle {
                        color: Some(code_color),
                        ..Default::default()
                    },
                ));
                i = end;
                continue;
            }
        }
        // WikiLink [[...]]
        if line[i..].starts_with("[[")
            && let Some(rel_end) = line[i + 2..].find("]]")
        {
            let end = i + 2 + rel_end + 2;
            out.push((
                (base + i)..(base + end),
                HighlightStyle {
                    color: Some(link_color),
                    underline: Some(UnderlineStyle {
                        color: Some(link_color),
                        thickness: gpui_kit::px(1.0),
                        wavy: false,
                    }),
                    ..Default::default()
                },
            ));
            i = end;
            continue;
        }
        // Strong **...** or __...__
        if line[i..].starts_with("**") || line[i..].starts_with("__") {
            let delim = &line[i..i + 2];
            if let Some(rel_end) = line[i + 2..].find(delim)
                && rel_end > 0
            {
                let end = i + 2 + rel_end + 2;
                out.push((
                    (base + i)..(base + end),
                    HighlightStyle {
                        font_weight: Some(FontWeight::BOLD),
                        ..Default::default()
                    },
                ));
                i = end;
                continue;
            }
        }
        // Strikethrough ~~...~~
        if line[i..].starts_with("~~")
            && let Some(rel_end) = line[i + 2..].find("~~")
            && rel_end > 0
        {
            let end = i + 2 + rel_end + 2;
            out.push((
                (base + i)..(base + end),
                HighlightStyle {
                    strikethrough: Some(gpui_kit::StrikethroughStyle {
                        thickness: gpui_kit::px(1.0),
                        color: None,
                    }),
                    ..Default::default()
                },
            ));
            i = end;
            continue;
        }
        // Emphasis *...* or _..._
        if bytes[i] == b'*' || bytes[i] == b'_' {
            let delim = bytes[i] as char;
            if let Some(rel_end) = line[i + 1..].find(delim)
                && rel_end > 0
            {
                let end = i + 1 + rel_end + 1;
                out.push((
                    (base + i)..(base + end),
                    HighlightStyle {
                        font_style: Some(FontStyle::Italic),
                        ..Default::default()
                    },
                ));
                i = end;
                continue;
            }
        }
        i += line[i..].chars().next().map(char::len_utf8).unwrap_or(1);
    }
}

/// Returns `true` when `language` should use Collectives' custom highlighter
/// factory (Markdown or one of our 15 specialized stream grammars) rather than
/// `gpui-component`'s built-in `syntect` factory.
pub fn uses_custom_highlighter(language: &str) -> bool {
    resolve_language_for_fence(language) == "markdown"
        || custom_grammar_for_language(language).is_some()
}

/// Build an `InputHighlighterFactory` that routes our 17 custom grammars and live Markdown
/// through Collectives' specialized lexers, while letting `gpui-component`'s built-in `syntect`
/// backend handle standard languages (or using custom fallback cleanly).
pub fn collectives_highlighter_factory() -> InputHighlighterFactory {
    Rc::new(|language: &str| {
        if resolve_language_for_fence(language) == "markdown" {
            return Some(Box::new(MarkdownInputHighlighter::new()) as Box<dyn InputHighlighter>);
        }
        if let Some(kind) = custom_grammar_for_language(language) {
            return Some(Box::new(CustomStreamInputHighlighter::new(
                language.to_string(),
                kind,
            )) as Box<dyn InputHighlighter>);
        }
        None
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_all_custom_and_special_filenames() {
        let cases = [
            ("main.zig", "zig"),
            ("Lit.shader", "hlsl"),
            ("post.hlsl", "hlsl"),
            ("water.glsl", "glsl"),
            ("bloom.frag", "glsl"),
            ("compute.wgsl", "wgsl"),
            ("player.gd", "gdscript"),
            ("server.ex", "elixir"),
            ("schema.graphql", "graphql"),
            ("infra.tf", "terraform"),
            ("flake.nix", "nix"),
            ("schema.prisma", "prisma"),
            ("Vault.sol", "solidity"),
            ("Makefile", "makefile"),
            ("build.bat", "batch"),
            (".env.local", "dotenv"),
            ("App.svelte", "svelte"),
            ("index.astro", "astro"),
            ("tsconfig.jsonc", "jsonc"),
            ("Game.csproj", "xml"),
            ("theme.uss", "css"),
            ("Main.unity", "yaml"),
            ("CMakeLists.txt", "cmake"),
            ("Dockerfile", "dockerfile"),
        ];
        for (file, expected) in cases {
            assert_eq!(resolve_language_for_path(file), expected, "file {file}");
        }
    }

    #[test]
    fn custom_grammars_emit_semantic_tokens() {
        let samples = [
            (
                CustomGrammarKind::Zig,
                "pub fn add(a: i32, b: i32) i32 { return a + b; }",
            ),
            (
                CustomGrammarKind::Hlsl,
                "float4 frag(v2f i) : SV_Target { return float4(1.0, 0.5, 0.2, 1.0); }",
            ),
            (
                CustomGrammarKind::Glsl,
                "uniform mat4 uMVP; vec4 color = vec4(1.0);",
            ),
            (
                CustomGrammarKind::Wgsl,
                "@vertex fn main(@location(0) pos: vec3f) -> vec4f { return vec4f(pos, 1.0); }",
            ),
            (
                CustomGrammarKind::GdScript,
                "@export var speed: float = 5.0\nfunc _process(delta): pass",
            ),
            (
                CustomGrammarKind::Elixir,
                "defmodule Math do\n  def add(a, b), do: a + b\nend",
            ),
            (
                CustomGrammarKind::GraphQl,
                "query GetUser($id: ID!) { user(id: $id) { name } }",
            ),
            (
                CustomGrammarKind::Terraform,
                "resource \"aws_s3_bucket\" \"notes\" { bucket = \"collectives\" }",
            ),
            (
                CustomGrammarKind::Solidity,
                "contract Vault { uint256 public balance = 0; }",
            ),
            (
                CustomGrammarKind::CSharp,
                "[SerializeField]\npublic async Task<int> Run(string name) => 42;",
            ),
        ];
        for (kind, sample) in samples {
            let tokens = tokenize_custom_grammar(kind, sample);
            assert!(!tokens.is_empty(), "expected tokens for {kind:?}");
        }
    }

    #[test]
    fn formats_code_language_labels() {
        assert_eq!(format_code_language_label("cpp"), "C++");
        assert_eq!(format_code_language_label("csharp"), "C#");
        assert_eq!(format_code_language_label("rs"), "Rust");
        assert_eq!(format_code_language_label("ts"), "TypeScript");
        assert_eq!(format_code_language_label(""), "Text");
        assert_eq!(format_code_language_label("zig"), "zig");
    }
}

import { describe, expect, it } from 'vitest';
import { EditorState } from '@codemirror/state';
import { EditorView } from '@codemirror/view';
import { LanguageDescription } from '@codemirror/language';
import { codeLanguages } from './code-languages';
import { codeSyntaxHighlighting, sourceLanguageDescription } from './code-presentation';

describe('expanded programming language highlighting', () => {
  it.each([
    ['main.zig', 'Zig'],
    ['Lit.shader', 'HLSL'],
    ['post.hlsl', 'HLSL'],
    ['water.glsl', 'GLSL'],
    ['bloom.frag', 'GLSL'],
    ['compute.wgsl', 'WGSL'],
    ['player.gd', 'GDScript'],
    ['server.ex', 'Elixir'],
    ['schema.graphql', 'GraphQL'],
    ['infra.tf', 'Terraform'],
    ['flake.nix', 'Nix'],
    ['schema.prisma', 'Prisma'],
    ['Vault.sol', 'Solidity'],
    ['Makefile', 'Makefile'],
    ['build.bat', 'Batch'],
    ['.env.local', 'Dotenv'],
    ['App.svelte', 'Svelte'],
    ['index.astro', 'Astro'],
    ['tsconfig.jsonc', 'JSONC'],
    ['Game.csproj', 'XML'],
    ['theme.uss', 'CSS'],
    ['Main.unity', 'YAML'],
    ['Main.kt', 'Kotlin'],
    ['App.swift', 'Swift'],
    ['main.dart', 'Dart'],
    ['script.lua', 'Lua'],
    ['app.rb', 'Ruby'],
    ['index.php', 'PHP'],
    ['CMakeLists.txt', 'CMake'],
    ['Dockerfile', 'Dockerfile'],
  ])('resolves %s to %s language grammar', (filename, expectedName) => {
    const match = sourceLanguageDescription(filename);
    expect(match?.name).toBe(expectedName);
  });

  it.each([
    ['zig', 'pub fn add(a: i32, b: i32) i32 { return a + b; }'],
    ['hlsl', 'float4 frag(v2f i) : SV_Target { return float4(1.0, 0.5, 0.2, 1.0); }'],
    ['glsl', 'uniform mat4 uMVP; vec4 color = vec4(1.0);'],
    ['wgsl', '@vertex fn main(@location(0) pos: vec3f) -> @builtin(position) vec4f { return vec4f(pos, 1.0); }'],
    ['gdscript', '@export var speed: float = 5.0\nfunc _process(delta): pass'],
    ['elixir', 'defmodule Math do\n  def add(a, b), do: a + b\nend'],
    ['graphql', 'query GetUser($id: ID!) { user(id: $id) { name } }'],
    ['terraform', 'resource "aws_s3_bucket" "notes" { bucket = "collectives" }'],
    ['solidity', 'contract Vault { uint256 public balance = 0; }'],
    ['kotlin', 'data class User(val name: String, val active: Boolean = true)'],
    ['swift', 'struct Point { let x: Double; func norm() -> Double { return x } }'],
    ['lua', 'local function greet(name) return "hi " .. name end'],
  ])('highlights %s code with theme syntax token classes', async (alias, sample) => {
    const desc = LanguageDescription.matchLanguageName(codeLanguages, alias, true);
    expect(desc).not.toBeNull();
    const support = await desc!.load();
    const parent = document.createElement('div');
    document.body.appendChild(parent);
    const view = new EditorView({
      parent,
      state: EditorState.create({
        doc: sample,
        extensions: [support, codeSyntaxHighlighting],
      }),
    });
    const tokens = view.dom.querySelectorAll('[class*="cm-token-"]');
    expect(tokens.length).toBeGreaterThan(0);
    view.destroy();
    parent.remove();
  });
});

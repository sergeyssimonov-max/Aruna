import { defineConfig } from 'vitest/config'
import { svelte } from '@sveltejs/vite-plugin-svelte'

export default defineConfig({
  plugins: [svelte()],
  // The reader loads `cli/resources/fonts/UllikummiA.ttf`, which sits above this root; the dev
  // server refuses files outside it unless told otherwise. The build reads the file as it is.
  server: { fs: { allow: ['..'] } },
  build: {
    target: 'safari16',
  },
})

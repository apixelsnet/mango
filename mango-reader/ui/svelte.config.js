import { vitePreprocess } from '@sveltejs/vite-plugin-svelte';

// Ways of writing that Svelte still takes and means to drop one day. They are in many
// components; every other warning is worth reading, and would be lost among them.
const LATER = ['class_directive_deprecated', 'const_tag_deprecated', 'action_deprecated'];

export default {
  preprocess: vitePreprocess(),
  compilerOptions: { warningFilter: (warning) => !LATER.includes(warning.code) },
};

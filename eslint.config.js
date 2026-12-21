import js from '@eslint/js';
import globals from 'globals';

export default [
	js.configs.recommended,
	{ files: ['ui/**/*.js'], languageOptions: { globals: globals.browser } },
	{ files: ['tests/**/*.js'], languageOptions: { globals: globals.node } },
	{ rules: { quotes: ['error', 'single', { avoidEscape: true }], indent: ['error', 'tab'] } },
];

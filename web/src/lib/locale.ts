import { writable } from 'svelte/store';
import type { Locale } from '../paraglide/runtime.js';

export type { Locale };

export const locale = writable<Locale>('pt-BR');

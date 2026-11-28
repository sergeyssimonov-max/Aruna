/**
 * «Ḫattuša» находится по «hattusa»: снимаем диакритику и регистр.
 * Та же свертка, что в `inventory/filter.ts` (там она не экспортируется): у дерева и у описи
 * один алфавит поиска.
 */
export const fold = (s: string): string => s.toLowerCase().normalize('NFD').replace(/\p{M}/gu, '')

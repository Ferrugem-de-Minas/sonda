import { expect, it } from 'vitest';
import { guessKeys } from './crossing';

it('finds the same key under different spellings', () => {
  const customers = ['id', 'name', 'email', 'city'];
  for (const mine of ['e_mail', 'email', 'E-mail']) expect(guessKeys('attendees', ['attendee', mine, 'date'], 'customers', customers)).toEqual([mine, 'email']);
  expect(guessKeys('pagos', ['nome', 'cpf'], 'cadastro', ['nome', 'documento'])).toEqual(['cpf', 'documento']);
});

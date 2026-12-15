import { describe, expect, it } from 'vitest';
import { sourceKey } from './FlowPage';

describe('a source of its own', () => {
  it('gets a key the server takes from whatever name it has', () => {
    expect(sourceKey('Şehir Rehberi API')).toBe('sehir-rehberi-api');
    expect(sourceKey('Ödeme Çağrısı')).toBe('odeme-cagrisi');
    expect(sourceKey('X')).toBe('kaynak-x');
    expect(sourceKey('a'.repeat(60))).toHaveLength(40);
  });
});

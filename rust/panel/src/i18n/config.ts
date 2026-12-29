import i18next from 'i18next';
import { initReactI18next } from 'react-i18next';
import en from './en.json';

// The panel speaks English only (owner, 29 Dec 2026): one catalog, one language, whatever the
// browser says.

void i18next.use(initReactI18next).init({
  resources: { en: { translation: en } },
  lng: 'en',
  fallbackLng: 'en',
  supportedLngs: ['en'],
  defaultNS: 'translation',
  interpolation: { escapeValue: false },
  returnEmptyString: false,
  initAsync: false,
  // No promotional console line from the library.
  showSupportNotice: false,
});

export default i18next;

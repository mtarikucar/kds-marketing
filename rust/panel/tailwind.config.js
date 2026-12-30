import animate from 'tailwindcss-animate';

// Jeeta's workbench scale. The legacy marketing application has its own theme.

/**
 * A colour of the theme (a CSS variable), that also takes an opacity: `bg-primary/10`. Given as a
 * plain `var(--…)`, Tailwind drops such a class from the build without a word.
 */
const token = (name) => ({ opacityValue }) =>
  opacityValue === undefined || String(opacityValue).startsWith('var(')
    ? `var(${name})`
    : `color-mix(in srgb, var(${name}) calc(${opacityValue} * 100%), transparent)`;

/** @type {import('tailwindcss').Config} */
export default {
  darkMode: 'class',
  content: ['./index.html', './src/**/*.{ts,tsx}'],
  theme: {
    container: {
      center: true,
      padding: '2rem',
      screens: {
        '2xl': '1400px',
      },
    },
    extend: {
      // Console type scale (additive — Tailwind's default text-* sizes remain).
      fontSize: {
        micro: ['0.75rem', { lineHeight: '1rem', letterSpacing: '0' }],
        caption: ['0.8125rem', { lineHeight: '1.125rem' }],
        'body-lg': ['1.0625rem', { lineHeight: '1.6rem' }],
        h3: ['1.125rem', { lineHeight: '1.5rem', fontWeight: '500' }],
        h2: ['1.375rem', { lineHeight: '1.75rem', fontWeight: '500' }],
        h1: ['2rem', { lineHeight: '2.5rem', letterSpacing: '-0.025em', fontWeight: '400' }],
        display: ['2.25rem', { lineHeight: '2.5rem', letterSpacing: '-0.03em', fontWeight: '500' }],
      },
      colors: {
        border: {
          DEFAULT: token('--border'),
          strong: token('--border-strong'),
        },
        input: token('--input'),
        ring: token('--ring'),
        background: token('--background'),
        foreground: token('--foreground'),

        surface: {
          DEFAULT: token('--surface'),
          muted: token('--surface-muted'),
          raised: token('--surface-raised'),
        },

        primary: {
          DEFAULT: token('--primary'),
          foreground: token('--primary-foreground'),
          hover: token('--primary-hover'),
          50: '#eff4ff',
          100: '#dbe6ff',
          200: '#bdd0ff',
          300: '#90b0ff',
          400: '#5c85fb',
          500: '#3b6af4',
          600: '#2458e6',
          700: '#1d48c4',
          800: '#1e3f9e',
          900: '#1b357b',
          950: '#0f2350',
        },

        brand: {
          navy: {
            DEFAULT: token('--brand-navy'),
            foreground: token('--brand-navy-foreground'),
          },
          accent: {
            DEFAULT: token('--brand-accent'),
            foreground: token('--brand-accent-foreground'),
            hover: token('--brand-accent-hover'),
            subtle: token('--brand-accent-subtle'),
          },
        },

        secondary: {
          DEFAULT: token('--secondary'),
          foreground: token('--secondary-foreground'),
        },

        slate: {
          50: '#f8fafc',
          100: '#f1f5f9',
          200: '#e2e8f0',
          300: '#cbd5e1',
          400: '#94a3b8',
          500: '#64748b',
          600: '#475569',
          700: '#334155',
          800: '#1e293b',
          900: '#0f172a',
          950: '#020617',
        },

        destructive: {
          DEFAULT: token('--destructive'),
          foreground: token('--destructive-foreground'),
        },

        danger: {
          DEFAULT: token('--danger'),
          subtle: token('--danger-subtle'),
          foreground: token('--danger-foreground'),
        },

        info: {
          DEFAULT: token('--info'),
          subtle: token('--info-subtle'),
          foreground: token('--info-foreground'),
        },

        success: {
          DEFAULT: token('--success'),
          subtle: token('--success-subtle'),
          foreground: token('--success-foreground'),
          50: '#f0fdf4',
          100: '#dcfce7',
          200: '#bbf7d0',
          300: '#86efac',
          400: '#4ade80',
          500: '#22c55e',
          600: '#16a34a',
          700: '#15803d',
          800: '#166534',
          900: '#14532d',
        },

        warning: {
          DEFAULT: token('--warning'),
          subtle: token('--warning-subtle'),
          foreground: token('--warning-foreground'),
          50: '#fefce8',
          100: '#fef9c3',
          200: '#fef08a',
          300: '#fde047',
          400: '#facc15',
          500: '#eab308',
          600: '#ca8a04',
          700: '#a16207',
          800: '#854d0e',
          900: '#713f12',
        },

        muted: {
          DEFAULT: token('--muted'),
          foreground: token('--muted-foreground'),
        },

        accent: {
          DEFAULT: token('--accent'),
          foreground: token('--accent-foreground'),
        },

        popover: {
          DEFAULT: token('--popover'),
          foreground: token('--popover-foreground'),
        },

        card: {
          DEFAULT: token('--card'),
          foreground: token('--card-foreground'),
        },

        chart: {
          1: token('--chart-1'),
          2: token('--chart-2'),
          3: token('--chart-3'),
          4: token('--chart-4'),
          5: token('--chart-5'),
          6: token('--chart-6'),
          7: token('--chart-7'),
          8: token('--chart-8'),
        },
      },

      boxShadow: {
        xs: '0 1px 2px 0 rgb(0 0 0 / 0.05)',
        sm: '0 1px 3px 0 rgb(0 0 0 / 0.1), 0 1px 2px -1px rgb(0 0 0 / 0.1)',
        DEFAULT: '0 4px 6px -1px rgb(0 0 0 / 0.1), 0 2px 4px -2px rgb(0 0 0 / 0.1)',
        md: '0 4px 6px -1px rgb(0 0 0 / 0.1), 0 2px 4px -2px rgb(0 0 0 / 0.1)',
        lg: '0 10px 15px -3px rgb(0 0 0 / 0.1), 0 4px 6px -4px rgb(0 0 0 / 0.1)',
        xl: '0 20px 25px -5px rgb(0 0 0 / 0.1), 0 8px 10px -6px rgb(0 0 0 / 0.1)',
        '2xl': '0 25px 50px -12px rgb(0 0 0 / 0.25)',
      },

      borderRadius: {
        sm: '0.375rem',
        DEFAULT: 'var(--radius)',
        md: 'var(--radius)',
        lg: '0.75rem',
        xl: '1rem',
        '2xl': '1.5rem',
      },

      fontFamily: {
        sans: ['IBM Plex Sans', 'system-ui', '-apple-system', 'sans-serif'],
        heading: ['IBM Plex Sans', 'system-ui', 'sans-serif'],
        display: ['IBM Plex Sans', 'system-ui', 'sans-serif'],
      },

      spacing: {
        4.5: '1.125rem',
        13: '3.25rem',
        15: '3.75rem',
        18: '4.5rem',
      },

      keyframes: {
        'accordion-down': {
          from: { height: '0' },
          to: { height: 'var(--radix-accordion-content-height)' },
        },
        'accordion-up': {
          from: { height: 'var(--radix-accordion-content-height)' },
          to: { height: '0' },
        },
        fadeIn: {
          '0%': { opacity: '0' },
          '100%': { opacity: '1' },
        },
        fadeOut: {
          '0%': { opacity: '1' },
          '100%': { opacity: '0' },
        },
        slideUp: {
          '0%': { transform: 'translateY(10px)', opacity: '0' },
          '100%': { transform: 'translateY(0)', opacity: '1' },
        },
        slideDown: {
          '0%': { transform: 'translateY(-10px)', opacity: '0' },
          '100%': { transform: 'translateY(0)', opacity: '1' },
        },
        slideLeft: {
          '0%': { transform: 'translateX(10px)', opacity: '0' },
          '100%': { transform: 'translateX(0)', opacity: '1' },
        },
        slideRight: {
          '0%': { transform: 'translateX(-10px)', opacity: '0' },
          '100%': { transform: 'translateX(0)', opacity: '1' },
        },
        float: {
          '0%, 100%': { transform: 'translateY(0)' },
          '50%': { transform: 'translateY(-10px)' },
        },
        pulse: {
          '0%, 100%': { opacity: '1' },
          '50%': { opacity: '0.5' },
        },
        scaleIn: {
          '0%': { transform: 'scale(0.95)', opacity: '0' },
          '100%': { transform: 'scale(1)', opacity: '1' },
        },
      },
      animation: {
        'accordion-down': 'accordion-down 0.2s ease-out',
        'accordion-up': 'accordion-up 0.2s ease-out',
        'fade-in': 'fadeIn 0.3s ease-out',
        'fade-out': 'fadeOut 0.3s ease-out',
        'slide-up': 'slideUp 0.3s ease-out',
        'slide-down': 'slideDown 0.3s ease-out',
        'slide-left': 'slideLeft 0.3s ease-out',
        'slide-right': 'slideRight 0.3s ease-out',
        float: 'float 3s ease-in-out infinite',
        pulse: 'pulse 2s ease-in-out infinite',
        'scale-in': 'scaleIn 0.2s ease-out',
      },

      transitionDuration: {
        fast: '120ms',
        base: '180ms',
        slow: '240ms',
        250: '250ms',
        350: '350ms',
      },

      transitionTimingFunction: {
        standard: 'cubic-bezier(.2,.8,.2,1)',
      },

      zIndex: {
        60: '60',
        70: '70',
        80: '80',
        90: '90',
        100: '100',
      },
    },
  },
  plugins: [animate, ({ addVariant }) => addVariant('touch', '@media (pointer: coarse)')],
};

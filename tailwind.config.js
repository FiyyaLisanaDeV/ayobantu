/** @type {import('tailwindcss').Config} */
module.exports = {
  content: ["./crates/web/templates/**/*.html", "./crates/web/src/**/*.rs"],
  theme: {
    extend: {
      colors: {
        brand: {
          navy: "var(--ab-navy)",
          "navy-dark": "var(--ab-navy-dark)",
          blue: "var(--ab-blue)",
          cyan: "var(--ab-cyan)",
          yellow: "var(--ab-yellow)",
          "yellow-hover": "var(--ab-yellow-hover)",
          surface: "var(--ab-surface)",
          card: "var(--ab-card)",
          tint: "var(--ab-tint)",
        },
        ab: {
          ink: "var(--ab-ink)",
          muted: "var(--ab-muted)",
          placeholder: "var(--ab-placeholder)",
          divider: "var(--ab-divider)",
        },
        status: {
          success: "var(--ab-success)",
          warning: "var(--ab-warning)",
          danger: "var(--ab-danger)",
        },
      },
      fontFamily: {
        sans: ['"Plus Jakarta Sans"', "Inter", "ui-sans-serif", "system-ui", "sans-serif"],
      },
      borderRadius: {
        mockup: "24px",
        nav: "14px",
      },
      boxShadow: {
        "mockup-card": "var(--ab-shadow-card)",
      },
    },
  },
  plugins: [],
};

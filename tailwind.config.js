/** @type {import('tailwindcss').Config} */
module.exports = {
  content: ["./crates/web/templates/**/*.html", "./crates/web/src/**/*.rs"],
  theme: {
    extend: {
      colors: {
        brand: {
          navy: "#0B3D91",
          "navy-dark": "#082B69",
          blue: "#1565C0",
          yellow: "#FACC3B",
          "yellow-hover": "#EAB926",
          surface: "#F0F6FC",
          card: "#FFFFFF",
        },
        status: {
          success: "#15803D",
          warning: "#B45309",
          danger: "#B91C1C",
        },
      },
      fontFamily: {
        sans: ['"Plus Jakarta Sans"', "Inter", "ui-sans-serif", "system-ui", "sans-serif"],
      },
      boxShadow: {
        card: "0 6px 20px rgba(11, 61, 145, 0.06)",
      },
    },
  },
  plugins: [],
};

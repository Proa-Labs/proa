/** @type {import('tailwindcss').Config} */
module.exports = {
  darkMode: "class",
  content: [
    "./src/**/*.rs",
    "./src/blog/**/*.mdx",
    "./src/docs/**/*.mdx",
  ],
  theme: {
    extend: {
      colors: {
        brand: "#ff6a13",
      },
      fontFamily: {
        sans: ["var(--font-sans)"],
        display: ["var(--font-display)"],
        mono: ["var(--font-mono)"],
      },
    },
  },
};

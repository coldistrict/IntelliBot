import type { Config } from "tailwindcss";

const config: Config = {
  content: [
    "./app/**/*.{ts,tsx}",
    "./components/**/*.{ts,tsx}",
    "./lib/**/*.{ts,tsx}",
  ],
  theme: {
    extend: {
      colors: {
        canvas: "#f6f8fb",
        paper: "#f8fafc",
        brand: "#245bdf",
        line: "#e2e7ef",
        slateText: "#5c6980",
        ink: "#151f34",
        ember: "#cc4051",
        pine: "#078563",
        mist: "#e7edf5",
        amber: {
          DEFAULT: "#b9892e",
          soft: "#f0d18a",
          deep: "#6a4c0a",
        },
      },
      fontFamily: {
        sans: ["Inter Variable", "ui-sans-serif", "system-ui", "sans-serif"],
        serif: ["Inter Variable", "ui-sans-serif", "system-ui", "sans-serif"],
      },
      opacity: {
        8: "0.08", 12: "0.12", 15: "0.15", 42: "0.42", 45: "0.45",
        48: "0.48", 52: "0.52", 54: "0.54", 55: "0.55", 58: "0.58",
        62: "0.62", 64: "0.64", 65: "0.65", 72: "0.72",
      },
      boxShadow: {
        panel: "0 2px 5px rgba(25, 40, 78, 0.035), 0 1px 2px rgba(25, 40, 78, 0.025)",
        lift: "0 2px 4px rgba(21, 29, 26, 0.06), 0 12px 32px rgba(21, 29, 26, 0.09)",
      },
    },
  },
  plugins: [],
};

export default config;

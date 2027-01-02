const fs = require("fs");
process.stdin.setRawMode(true);
process.stdin.on("data", (d) => fs.appendFileSync(process.argv[2], d));
fs.writeFileSync(process.argv[3], String(process.pid));
console.log("waiting for text");
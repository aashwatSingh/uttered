import ctypes, sys
ctypes.windll.kernel32.SetConsoleTitleW("uttered-console")
while True:
    line = input("> ")
    with open(sys.argv[1], "a", encoding="utf-8") as out:
        out.write("[" + line + "]\n")

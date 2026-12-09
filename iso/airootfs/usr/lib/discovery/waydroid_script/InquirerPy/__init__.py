"""DiscoveryOS: a stand-in for InquirerPy, which Arch does not package.

Discovery runs waydroid_script only with its command-line arguments
(main.py -a 11 install microg), never its interactive menu, which is the
only place InquirerPy is used. Asking for the menu says so instead.
"""


class _NoMenu:
    def __getattr__(self, name):
        def menu(*args, **kwargs):
            raise SystemExit("The interactive menu is not available on DiscoveryOS. Use the commands instead: main.py -h")
        return menu


inquirer = _NoMenu()

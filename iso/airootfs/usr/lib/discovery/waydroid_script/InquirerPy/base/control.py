class Choice:
    """DiscoveryOS stand-in (see InquirerPy/__init__.py)."""

    def __init__(self, value=None, name=None, enabled=False):
        self.value, self.name, self.enabled = value, name, enabled

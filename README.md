# DataFlex-LSP
Language server for the DataFlex programming language.

See [features.md](doc/features.md) for current status of implementation.

## Installing
The easiest way to install and use DataFlex-LSP for Visual Studio Code is to install from the VSCode Marketplace, find [DataFlex Language Server](https://marketplace.visualstudio.com/items?itemName=DataFlex-dev.dataflex-lsp) extension and install it.
Now you can open any DataFlex workspace folder, and get full syntax highlighting, code completion, goto definition, etc.

You can also manually install the pre-built binary VSCode extension. The latest pre-built binary release is [v1.0.1](https://github.com/sonnyfalk/dataflex-lsp/releases), download `dataflex-lsp-win32-x64-1.0.1.vsix` for Windows, or `dataflex-lsp-darwin-arm64-1.0.1.vsix` for macOS.
In the VSCode Extensions tab, select `Install from VSIX`, and then install the downloaded .vsix file.

## Building
The LSP server can be built from source together with the VSCode extension, or it can be built standalone. The recommended way is to build it together with editor extensions via the `dataflex-lsp-workspace`, which also builds the VSCode extension.

## Build with dataflex-lsp-workspace
See instructions in [dataflex-lsp-workspace](https://github.com/sonnyfalk/dataflex-lsp-workspace).

# Switch between JDK 8 and 21 per project on Windows

Cart is an open-source Windows x64 version manager with a desktop GUI and a CLI. It stores each project's JDK and Node.js versions in `cart.toml`. With Cart's PowerShell integration enabled, entering a project directory updates `PATH` and `JAVA_HOME` in that session. Leaving the project restores the previous environment.

## Install Cart and enable PowerShell integration

Download the [Windows x64 installer](https://github.com/hanhan721/cart/releases/latest). Enable PowerShell integration in the installer and open a new PowerShell 7.2 or later window. Automatic switching requires PowerShell's Full Language mode. The GUI and CLI can also be used without shell integration.

To try directory switching in just the current PowerShell session, use the activation script from your installed Cart executable.

```powershell
cart.exe init pwsh | Out-String | Invoke-Expression
```

## Set up two projects

Run these commands in a workspace to create two example projects. The install commands select available releases in the requested version series. The `cart use` commands save the exact installed versions in each project's `cart.toml`.

```powershell
cart install java@8
cart install java@21
cart install node@20
cart install node@22

New-Item -ItemType Directory -Path legacy, modern

Set-Location legacy
cart use java@8
cart use node@20

Set-Location ../modern
cart use java@21
cart use node@22

Set-Location ..
```

To configure existing projects in the GUI, open Cart from the Start menu. Install the versions from the Tools view, then open the Project view, select a project directory, and choose Java and Node.js from the version lists. The GUI and CLI use the same `cart.toml`.

## Verify automatic switching

Run these commands from the parent directory of the two example projects. Start in a directory where no parent `cart.toml` applies if you want to verify that the original environment is restored.

```powershell
$originalJavaHome = $env:JAVA_HOME

Set-Location legacy
java -version
$env:JAVA_HOME
node --version

Set-Location ../modern
java -version
$env:JAVA_HOME
node --version

Set-Location ..
$env:JAVA_HOME -ceq $originalJavaHome
```

In `legacy`, Java reports `1.8.0_…`, `JAVA_HOME` points to the selected JDK 8 directory, and Node.js reports `v20.…`. In `modern`, the same commands report Java 21 and Node.js 22, and `JAVA_HOME` points to the JDK 21 directory. The final comparison returns `True` once you leave the projects.

Commit each `cart.toml` so teammates can run `cart install` from the project directory to install the pinned versions. For a version mismatch, run `cart list --details` in the project to see which config selected the version and where Cart found the executable.

[Cart on GitHub](https://github.com/hanhan721/cart) · [Full user guide (Chinese)](guide.md)
